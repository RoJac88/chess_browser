//! Lichess adapter.
//!
//! Uses `GET /api/games/user/{username}` with the NDJSON response type
//! (`Accept: application/x-ndjson`) and `pgnInJson=true`, so each line is one
//! JSON object carrying the stable game `id` and a full single-game `pgn`.
//! Games are requested `sort=dateAsc` for incremental paging: the cursor
//! remembers the last game's creation time and id, the next run asks
//! `since=<that time>` and drops the inclusive boundary game by id. Content
//! identity dedup (in the database) remains the correctness backstop.
//!
//! Server-side filtering supported: `since`, `until`, `max`, `perfType`,
//! `rated`, `color`, `vs`. A token in `LICHESS_TOKEN` raises the rate limit
//! (anonymous: 20 games/s, authenticated: up to 60).

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::types::ExternalGame;

use super::model::{GameFilters, Provider, TrackerSpec};
use super::provider::{
    FetchResult, FilterSupport, GameProvider, HttpTransport, ProviderCapabilities,
};

/// Lichess rejects `since` values below its epoch floor; clamp to it.
const LICHESS_MIN_SINCE_MS: i64 = 1_356_998_400_070;

pub(crate) static LICHESS: LichessProvider = LichessProvider;

pub struct LichessProvider;

impl GameProvider for LichessProvider {
    fn provider(&self) -> Provider {
        Provider::Lichess
    }

    fn capabilities(&self, spec: &TrackerSpec) -> ProviderCapabilities {
        match spec {
            TrackerSpec::PlayerGames { .. } => ProviderCapabilities {
                supports_incremental: true,
                server_side: FilterSupport {
                    since: true,
                    until: true,
                    max: true,
                    perf_types: true,
                    rated: true,
                    color: true,
                    opponent: true,
                },
            },
        }
    }

    fn fetch(
        &self,
        spec: &TrackerSpec,
        cursor: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<FetchResult> {
        let TrackerSpec::PlayerGames { username, filters } = spec;
        let cursor = parse_cursor(cursor);
        let url = build_url(username, filters, &cursor);
        let token = std::env::var("LICHESS_TOKEN").ok();
        let user_agent = format!(
            "{}/{}",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION")
        );
        let mut headers: Vec<(&str, &str)> = vec![
            ("Accept", "application/x-ndjson"),
            ("User-Agent", user_agent.as_str()),
        ];
        let auth;
        if let Some(token) = token.as_deref().filter(|t| !t.is_empty()) {
            auth = format!("Bearer {token}");
            headers.push(("Authorization", auth.as_str()));
        }

        let response = transport.get(&url, &headers)?;
        if response.status != 200 {
            return Err(crate::ChessBrowserError::Tracker(format!(
                "lichess returned HTTP {} for {url}",
                response.status
            )));
        }

        let mut games = Vec::new();
        let mut last_created_at = None;
        let mut last_id = None;
        for line in response.body.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(game) = serde_json::from_str::<LichessGame>(line) else {
                continue;
            };
            if cursor.last_id.as_deref() == Some(game.id.as_str()) {
                continue;
            }
            if let (Some(since), Some(created)) = (cursor.since_ms, game.created_at)
                && created < since
            {
                continue;
            }
            let Some(pgn) = game.pgn else {
                continue;
            };
            last_created_at = game.created_at;
            last_id = Some(game.id.clone());
            games.push(ExternalGame {
                external_id: game.id,
                pgn,
            });
        }

        // Advance the cursor only when something was actually returned;
        // otherwise leave the previous one in place.
        let next_cursor = last_id.map(|id| {
            let created = last_created_at
                .or(cursor.since_ms)
                .unwrap_or(LICHESS_MIN_SINCE_MS);
            let cursor = LichessCursor {
                since_ms: Some(created.max(LICHESS_MIN_SINCE_MS)),
                last_id: Some(id),
            };
            serde_json::to_string(&cursor).unwrap_or_default()
        });

        Ok(FetchResult { games, next_cursor })
    }
}

#[derive(Debug, Deserialize)]
struct LichessGame {
    id: String,
    #[serde(default)]
    pgn: Option<String>,
    #[serde(default, rename = "createdAt")]
    created_at: Option<i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LichessCursor {
    #[serde(default)]
    since_ms: Option<i64>,
    #[serde(default)]
    last_id: Option<String>,
}

fn parse_cursor(cursor: Option<&str>) -> LichessCursor {
    cursor
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}

fn build_url(username: &str, filters: &GameFilters, cursor: &LichessCursor) -> String {
    let mut params: Vec<String> = vec![
        "sort=dateAsc".into(),
        "pgnInJson=true".into(),
        "moves=true".into(),
        "tags=true".into(),
        "clocks=false".into(),
        "evals=false".into(),
        "opening=false".into(),
        "ongoing=false".into(),
        "finished=true".into(),
    ];

    let effective_since = filters
        .since
        .into_iter()
        .chain(cursor.since_ms)
        .max()
        .map(|since| since.max(LICHESS_MIN_SINCE_MS));
    if let Some(since) = effective_since {
        params.push(format!("since={since}"));
    }
    if let Some(until) = filters.until {
        params.push(format!("until={until}"));
    }
    if let Some(max) = filters.max {
        params.push(format!("max={max}"));
    }
    if !filters.perf_types.is_empty() {
        let perf = filters
            .perf_types
            .iter()
            .map(|perf| perf.as_str())
            .collect::<Vec<_>>()
            .join(",");
        params.push(format!("perfType={perf}"));
    }
    if let Some(rated) = filters.rated {
        params.push(format!("rated={rated}"));
    }
    if let Some(color) = filters.color {
        params.push(format!("color={}", color_name(color)));
    }
    if let Some(opponent) = filters.opponent.as_deref().filter(|o| !o.is_empty()) {
        params.push(format!("vs={}", percent_encode(opponent)));
    }

    format!(
        "https://lichess.org/api/games/user/{}?{}",
        percent_encode(username),
        params.join("&")
    )
}

fn color_name(color: crate::types::Color) -> &'static str {
    match color {
        crate::types::Color::White => "white",
        crate::types::Color::Black => "black",
    }
}

/// Minimal RFC 3986 unreserved-set percent encoding; avoids a `url`/`form_urlencoded`
/// dependency for the handful of query values a tracker builds.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracker::model::{PerfType, TrackerSpec};
    use crate::types::Color;
    use crate::tracker::provider::HttpTransport;

    struct FakeTransport {
        response: HttpResponse,
        seen_url: std::sync::Mutex<Option<String>>,
    }

    // Re-export the response type path locally for the fake.
    use super::super::provider::HttpResponse;

    impl HttpTransport for FakeTransport {
        fn get(&self, url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
            *self.seen_url.lock().unwrap() = Some(url.to_string());
            Ok(self.response.clone())
        }
    }

    fn body_game(id: &str, created_at: i64) -> String {
        format!(
            "{{\"id\":\"{id}\",\"createdAt\":{created_at},\"pgn\":\"[White \\\"a\\\"]\\n[Black \\\"b\\\"]\\n\\n1. e4 e5 *\"}}"
        )
    }

    #[test]
    fn builds_incremental_url_with_filters() {
        let filters = GameFilters {
            since: Some(1_600_000_000_000),
            until: Some(1_700_000_000_000),
            max: Some(10),
            perf_types: vec![PerfType::Blitz, PerfType::Rapid],
            rated: Some(true),
            color: Some(Color::White),
            opponent: Some("magnus".into()),
        };
        let spec = TrackerSpec::player_games("DrSoos", filters);
        let cursor = LichessCursor {
            since_ms: Some(1_650_000_000_000),
            last_id: Some("old".into()),
        };
        let url = build_url("DrSoos", spec.filters(), &cursor);
        assert!(url.starts_with("https://lichess.org/api/games/user/DrSoos?"));
        assert!(url.contains("sort=dateAsc"));
        assert!(url.contains("perfType=blitz,rapid"));
        assert!(url.contains("since=1650000000000")); // max(filter, cursor)
        assert!(url.contains("until=1700000000000"));
        assert!(url.contains("rated=true"));
        assert!(url.contains("color=white"));
        assert!(url.contains("vs=magnus"));
    }

    #[test]
    fn parses_ndjson_and_drops_the_cursor_boundary() {
        let body = format!(
            "{}\n{}\n",
            body_game("boundary", 1_650_000_000_000),
            body_game("fresh", 1_650_000_001_000)
        );
        let transport = FakeTransport {
            response: HttpResponse {
                status: 200,
                retry_after_secs: None,
                body,
            },
            seen_url: std::sync::Mutex::new(None),
        };
        let cursor = serde_json::to_string(&LichessCursor {
            since_ms: Some(1_650_000_000_000),
            last_id: Some("boundary".into()),
        })
        .unwrap();
        let spec = TrackerSpec::player_games("x", GameFilters::default());
        let result = LICHESS.fetch(&spec, Some(&cursor), &transport).unwrap();
        assert_eq!(result.games.len(), 1);
        assert_eq!(result.games[0].external_id, "fresh");
        let next: LichessCursor =
            serde_json::from_str(result.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(next.last_id.as_deref(), Some("fresh"));
        assert_eq!(next.since_ms, Some(1_650_000_001_000));
    }

    #[test]
    fn empty_response_keeps_the_cursor() {
        let transport = FakeTransport {
            response: HttpResponse {
                status: 200,
                retry_after_secs: None,
                body: String::new(),
            },
            seen_url: std::sync::Mutex::new(None),
        };
        let spec = TrackerSpec::player_games("x", GameFilters::default());
        let result = LICHESS.fetch(&spec, None, &transport).unwrap();
        assert!(result.games.is_empty());
        assert!(result.next_cursor.is_none());
    }
}
