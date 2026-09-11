//! Default [`HttpTransport`] implementation backed by `ureq` (blocking,
//! rustls). Feature-gated behind `providers` so consumers that never track
//! do not pull a TLS stack.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Result;

use super::provider::{HttpResponse, HttpTransport};

/// Total attempts (initial call plus retries) for retryable failures.
const MAX_ATTEMPTS: u32 = 6;
/// Exponential backoff base and cap.
const BASE_BACKOFF_MS: u64 = 500;
const MAX_BACKOFF_MS: u64 = 60_000;

/// Statuses worth retrying: rate limiting and transient server errors.
fn retryable_status(status: u16) -> bool {
    matches!(status, 429 | 500 | 502 | 503 | 504)
}

/// Exponential backoff with up to 25% jitter, capped.
fn backoff_delay(attempt: u32) -> Duration {
    let base = BASE_BACKOFF_MS.saturating_mul(1u64 << attempt.min(16));
    let capped = base.min(MAX_BACKOFF_MS);
    Duration::from_millis(capped.saturating_add(jitter_ms(capped)))
}

fn jitter_ms(bound: u64) -> u64 {
    if bound == 0 {
        return 0;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::from(elapsed.subsec_nanos()))
        .unwrap_or(0);
    nanos % (bound / 4 + 1)
}

pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            // Every tracker request fetches one bounded page (the engine
            // pages to exhaustion), so a generous per-request global cap can
            // only fire on a genuinely stuck connection — never on a healthy
            // but throttled export stream (Lichess paces anonymous exports at
            // ~20 games/s, so a page takes well under a minute).
            .timeout_resolve(Some(Duration::from_secs(10)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(15 * 60)))
            // Inspect 4xx/5xx ourselves: the Lichess adapter needs
            // `Retry-After` and a structured status rather than an opaque
            // status-code error.
            .http_status_as_error(false)
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpTransport for UreqTransport {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        let mut attempt = 0u32;
        loop {
            let mut request = self.agent.get(url);
            for (name, value) in headers {
                request = request.header(*name, *value);
            }

            match request.call() {
                Ok(mut response) => {
                    let status = response.status().as_u16();
                    let retry_after = response
                        .headers()
                        .get("retry-after")
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.trim().parse::<u64>().ok());

                    if retryable_status(status) && attempt + 1 < MAX_ATTEMPTS {
                        // Honour an explicit Retry-After, else back off.
                        let delay = retry_after
                            .map(Duration::from_secs)
                            .unwrap_or_else(|| backoff_delay(attempt));
                        std::thread::sleep(delay);
                        attempt += 1;
                        continue;
                    }

                    let body = response.body_mut().read_to_string().map_err(|error| {
                        crate::ChessBrowserError::Tracker(format!(
                            "HTTP body read failed: {error}"
                        ))
                    })?;
                    return Ok(HttpResponse {
                        status,
                        retry_after_secs: retry_after,
                        body,
                    });
                }
                Err(error) => {
                    if attempt + 1 < MAX_ATTEMPTS {
                        std::thread::sleep(backoff_delay(attempt));
                        attempt += 1;
                        continue;
                    }
                    return Err(crate::ChessBrowserError::Tracker(format!(
                        "HTTP request failed after {} attempts: {error}",
                        attempt + 1
                    )));
                }
            }
        }
    }
}
