//! Default [`HttpTransport`] implementation backed by `ureq` (blocking,
//! rustls). Feature-gated behind `providers` so consumers that never track
//! do not pull a TLS stack.

use std::time::Duration;

use crate::Result;

use super::provider::{HttpResponse, HttpTransport};

/// Retries on `429` using `Retry-After` (falling back to a fixed delay).
const MAX_RETRIES: u32 = 4;
const DEFAULT_RETRY_SECS: u64 = 5;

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
        let mut attempt = 0;
        loop {
            let mut request = self.agent.get(url);
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let mut response = request.call().map_err(|error| {
                crate::ChessBrowserError::Tracker(format!("HTTP request failed: {error}"))
            })?;

            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok());

            if status == 429 && attempt < MAX_RETRIES {
                attempt += 1;
                std::thread::sleep(Duration::from_secs(
                    retry_after.unwrap_or(DEFAULT_RETRY_SECS),
                ));
                continue;
            }

            let body = response.body_mut().read_to_string().map_err(|error| {
                crate::ChessBrowserError::Tracker(format!("HTTP body read failed: {error}"))
            })?;
            return Ok(HttpResponse {
                status,
                retry_after_secs: retry_after,
                body,
            });
        }
    }
}
