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
//! `rated`, `color`, `vs`, `analysed`. Variants are applied client-side by the
//! engine from the structured `GameMeta` this adapter attaches. A token in
//! `LICHESS_TOKEN` raises the rate limit (anonymous: 20 games/s, authenticated
//! up to 60).

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::types::{ExternalGame, GameMeta, JsonScalar, TimeControl, Variant};

use super::model::{GameFilters, Provider, TrackerSpec};
use super::provider::{
    ExtraKind, ExtraOption, FetchResult, FilterSupport, GameProvider, HttpTransport,
    ProviderCapabilities,
};

/// Lichess rejects `since` values below its epoch floor; clamp to it.
const LICHESS_MIN_SINCE_MS: i64 = 1_356_998_400_070;

const TIME_CONTROLS: &[TimeControl] = &[
    TimeControl::UltraBullet,
    TimeControl::Bullet,
    TimeControl::Blitz,
    TimeControl::Rapid,
    TimeControl::Classical,
    TimeControl::Correspondence,
];

const VARIANTS: &[Variant] = &[
    Variant::Standard,
    Variant::Chess960,
    Variant::Crazyhouse,
    Variant::Antichess,
    Variant::Atomic,
    Variant::Horde,
    Variant::KingOfTheHill,
    Variant::RacingKings,
    Variant::ThreeCheck,
];

const EXTRA: &[ExtraOption] = &[
    ExtraOption {
        key: "analysed",
        kind: ExtraKind::Flag,
        description: "only games with (or without) computer analysis",
    },
    ExtraOption {
        key: "clocks",
        kind: ExtraKind::Flag,
        description: "include clock comments in the PGN (default true; set false to opt out)",
    },
    ExtraOption {
        key: "evals",
        kind: ExtraKind::Flag,
        description: "include evaluation comments in the PGN (default true; set false to opt out)",
    },
];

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
                    time_controls: true,
                    // Lichess has no `variant` query parameter.
                    variants: false,
                    rated: true,
                    color: true,
                    opponent: true,
                },
                time_controls: TIME_CONTROLS,
                variants: VARIANTS,
                extra: EXTRA,
                player_scoped: true,
                supports_rated: true,
            },
            TrackerSpec::BroadcastGames { .. } => super::broadcasts::capabilities(),
        }
    }

    fn seed_cursor(&self, now_ms: i64) -> String {
        format!(
            "{{\"since_ms\":{},\"last_id\":null}}",
            now_ms.max(LICHESS_MIN_SINCE_MS)
        )
    }

    fn fetch(
        &self,
        spec: &TrackerSpec,
        cursor: Option<&str>,
        page_cap: Option<u32>,
        transport: &dyn HttpTransport,
    ) -> Result<FetchResult> {
        let TrackerSpec::PlayerGames { username, filters } = spec else {
            return super::broadcasts::fetch(spec, cursor, page_cap, transport);
        };
        let cursor = parse_cursor(cursor);
        // The engine pages with an explicit per-request cap; fall back to the
        // user's run budget for direct adapter use.
        let request_max = page_cap.or(filters.max);
        let url = build_url(username, filters, &cursor, request_max);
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
        // Cursor frontier tracks the last raw game returned, independent of
        // what the engine's client-side filters keep, so filtered games do
        // not stall or skip the frontier.
        let mut last_seen: Option<(String, Option<i64>)> = None;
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
            last_seen = Some((game.id.clone(), game.created_at));
            let meta = game.meta();
            let Some(pgn) = game.pgn else {
                continue;
            };
            games.push(ExternalGame {
                external_id: game.id,
                pgn,
                meta,
            });
        }

        let next_cursor = last_seen.map(|(id, created)| {
            let created = created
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
    #[serde(default)]
    rated: Option<bool>,
    #[serde(default)]
    speed: Option<String>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    players: Option<LichessPlayers>,
}

impl LichessGame {
    fn meta(&self) -> GameMeta {
        GameMeta {
            time_control: self.speed.as_deref().and_then(TimeControl::parse),
            variant: self.variant.as_deref().and_then(Variant::parse),
            rated: self.rated,
            white: self.player_name(true),
            black: self.player_name(false),
            created_at_ms: self.created_at,
        }
    }

    fn player_name(&self, white: bool) -> Option<String> {
        let players = self.players.as_ref()?;
        let player = if white {
            players.white.as_ref()
        } else {
            players.black.as_ref()
        }?;
        player.user.as_ref()?.name.clone()
    }
}

#[derive(Debug, Deserialize)]
struct LichessPlayers {
    #[serde(default)]
    white: Option<LichessPlayer>,
    #[serde(default)]
    black: Option<LichessPlayer>,
}

#[derive(Debug, Deserialize)]
struct LichessPlayer {
    #[serde(default)]
    user: Option<LichessUser>,
}

#[derive(Debug, Deserialize)]
struct LichessUser {
    #[serde(default)]
    name: Option<String>,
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

fn build_url(
    username: &str,
    filters: &GameFilters,
    cursor: &LichessCursor,
    max: Option<u32>,
) -> String {
    let mut params: Vec<String> = vec![
        "sort=dateAsc".into(),
        "pgnInJson=true".into(),
        "moves=true".into(),
        "tags=true".into(),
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
    if let Some(max) = max {
        params.push(format!("max={max}"));
    }
    if !filters.time_controls.is_empty() {
        let perf = filters
            .time_controls
            .iter()
            .map(|time_control| time_control.as_str())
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

    // Clock and eval annotations are on by default so imported games keep
    // their `%clk`/`%eval` comments; provider-only options can opt out.
    params.push(format!("clocks={}", flag_extra(filters, "clocks").unwrap_or(true)));
    params.push(format!("evals={}", flag_extra(filters, "evals").unwrap_or(true)));
    if let Some(analysed) = flag_extra(filters, "analysed") {
        params.push(format!("analysed={analysed}"));
    }

    format!(
        "https://lichess.org/api/games/user/{}?{}",
        percent_encode(username),
        params.join("&")
    )
}

fn flag_extra(filters: &GameFilters, key: &str) -> Option<bool> {
    match filters.extra.get(key) {
        Some(JsonScalar::Flag(flag)) => Some(*flag),
        _ => None,
    }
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
    use crate::tracker::provider::HttpResponse;
    use crate::types::Color;

    struct FakeTransport {
        response: HttpResponse,
    }

    impl HttpTransport for FakeTransport {
        fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
            Ok(self.response.clone())
        }
    }

    struct CapturingTransport {
        url: std::sync::Mutex<String>,
    }

    impl HttpTransport for CapturingTransport {
        fn get(&self, url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
            *self.url.lock().unwrap() = url.to_string();
            Ok(HttpResponse {
                status: 200,
                retry_after_secs: None,
                body: String::new(),
            })
        }
    }

    fn body_game(id: &str, created_at: i64) -> String {
        format!(
            "{{\"id\":\"{id}\",\"createdAt\":{created_at},\"rated\":true,\
             \"speed\":\"blitz\",\"variant\":\"standard\",\
             \"players\":{{\"white\":{{\"user\":{{\"name\":\"Alice\"}}}},\
             \"black\":{{\"user\":{{\"name\":\"Bob\"}}}}}},\
             \"pgn\":\"[White \\\"Alice\\\"]\\n[Black \\\"Bob\\\"]\\n\\n1. e4 e5 *\"}}"
        )
    }

    #[test]
    fn builds_incremental_url_with_filters() {
        let filters = GameFilters {
            since: Some(1_600_000_000_000),
            until: Some(1_700_000_000_000),
            max: Some(10),
            time_controls: vec![TimeControl::Blitz, TimeControl::Rapid],
            variants: vec![Variant::Standard],
            rated: Some(true),
            color: Some(Color::White),
            opponent: Some("magnus".into()),
            extra: [("analysed".to_string(), JsonScalar::Flag(true))].into(),
        };
        let cursor = LichessCursor {
            since_ms: Some(1_650_000_000_000),
            last_id: Some("old".into()),
        };
        let url = build_url("DrSoos", &filters, &cursor, Some(10));
        assert!(url.starts_with("https://lichess.org/api/games/user/DrSoos?"));
        assert!(url.contains("sort=dateAsc"));
        assert!(url.contains("perfType=blitz,rapid"));
        assert!(url.contains("since=1650000000000")); // max(filter, cursor)
        assert!(url.contains("until=1700000000000"));
        assert!(url.contains("max=10"));
        assert!(url.contains("rated=true"));
        assert!(url.contains("color=white"));
        assert!(url.contains("vs=magnus"));
        assert!(url.contains("analysed=true"));
        // Clock and eval annotations default on so `%clk`/`%eval` survive.
        assert!(url.contains("clocks=true"));
        assert!(url.contains("evals=true"));
    }

    #[test]
    fn clock_and_eval_annotations_can_opt_out() {
        let filters = GameFilters {
            extra: [
                ("clocks".to_string(), JsonScalar::Flag(false)),
                ("evals".to_string(), JsonScalar::Flag(false)),
            ]
            .into(),
            ..Default::default()
        };
        let url = build_url("x", &filters, &LichessCursor::default(), None);
        assert!(url.contains("clocks=false"));
        assert!(url.contains("evals=false"));
    }

    #[test]
    fn seed_cursor_starts_at_now() {
        let cursor: LichessCursor =
            serde_json::from_str(&LICHESS.seed_cursor(1_700_000_000_000)).unwrap();
        assert_eq!(cursor.since_ms, Some(1_700_000_000_000));
        assert!(cursor.last_id.is_none());
    }

    #[test]
    fn parses_ndjson_meta_and_advances_past_raw_last() {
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
        };
        let cursor = serde_json::to_string(&LichessCursor {
            since_ms: Some(1_650_000_000_000),
            last_id: Some("boundary".into()),
        })
        .unwrap();
        let spec = TrackerSpec::player_games("x", GameFilters::default());
        let result = LICHESS
            .fetch(&spec, Some(&cursor), None, &transport)
            .unwrap();
        assert_eq!(result.games.len(), 1);
        assert_eq!(result.games[0].external_id, "fresh");
        assert_eq!(result.games[0].meta.time_control, Some(TimeControl::Blitz));
        assert_eq!(result.games[0].meta.variant, Some(Variant::Standard));
        assert_eq!(result.games[0].meta.rated, Some(true));
        assert_eq!(result.games[0].meta.white.as_deref(), Some("Alice"));
        assert_eq!(result.games[0].meta.black.as_deref(), Some("Bob"));
        let next: LichessCursor =
            serde_json::from_str(result.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(next.last_id.as_deref(), Some("fresh"));
        assert_eq!(next.since_ms, Some(1_650_000_001_000));
    }

    #[test]
    fn fetch_requests_clocks_and_evals_by_default() {
        let transport = CapturingTransport {
            url: std::sync::Mutex::new(String::new()),
        };
        let spec = TrackerSpec::player_games("x", GameFilters::default());
        LICHESS.fetch(&spec, None, None, &transport).unwrap();
        let url = transport.url.lock().unwrap().clone();
        assert!(url.contains("clocks=true"), "url: {url}");
        assert!(url.contains("evals=true"), "url: {url}");
    }

    #[test]
    fn empty_response_keeps_the_cursor() {
        let transport = FakeTransport {
            response: HttpResponse {
                status: 200,
                retry_after_secs: None,
                body: String::new(),
            },
        };
        let spec = TrackerSpec::player_games("x", GameFilters::default());
        let result = LICHESS.fetch(&spec, None, None, &transport).unwrap();
        assert!(result.games.is_empty());
        assert!(result.next_cursor.is_none());
    }
}
