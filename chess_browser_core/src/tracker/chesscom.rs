//! chess.com PubAPI adapter.
//!
//! chess.com's public read-only API exposes finished games one calendar month
//! at a time: `GET /pub/player/{username}/games/archives` lists the available
//! months in ascending order, and
//! `GET /pub/player/{username}/games/{YYYY}/{MM}` returns every game finished
//! in that month, in ascending game-end-time order. There is no server-side
//! filtering, so the engine applies every filter client-side from the
//! structured [`GameMeta`] this adapter attaches.
//!
//! Incremental paging: the cursor remembers the last raw game's end time and
//! url. A fetch starts at the archive containing that time, skips through the
//! boundary game by url, and keeps pulling months until it has filled the
//! requested page (or run out of archives), so a short page always means the
//! provider is exhausted. `until` also caps the month range so a bounded
//! backfill does not drag in every later archive.

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::types::{ExternalGame, GameMeta, TimeControl, Variant};

use super::model::{Provider, TrackerSpec};
use super::provider::{
    ExtraOption, FetchResult, FilterSupport, GameProvider, HttpTransport, ProviderCapabilities,
};

const API_BASE: &str = "https://api.chess.com/pub/player";

/// chess.com's `time_class` vocabulary: `daily` maps to the neutral
/// correspondence slot via [`TimeControl::parse`].
const TIME_CONTROLS: &[TimeControl] = &[
    TimeControl::Bullet,
    TimeControl::Blitz,
    TimeControl::Rapid,
    TimeControl::Correspondence,
];

/// chess.com's `rules` vocabulary has no antichess/atomic/horde/racing-kings.
const VARIANTS: &[Variant] = &[
    Variant::Standard,
    Variant::Chess960,
    Variant::Crazyhouse,
    Variant::KingOfTheHill,
    Variant::ThreeCheck,
];

const EXTRA: &[ExtraOption] = &[];

pub(crate) static CHESSCOM: ChessComProvider = ChessComProvider;

pub struct ChessComProvider;

impl GameProvider for ChessComProvider {
    fn provider(&self) -> Provider {
        Provider::ChessCom
    }

    fn capabilities(&self, spec: &TrackerSpec) -> ProviderCapabilities {
        match spec {
            TrackerSpec::PlayerGames { .. } => ProviderCapabilities {
                supports_incremental: true,
                // The PubAPI has no filter parameters at all; the engine
                // applies every filter client-side from `GameMeta`.
                server_side: FilterSupport::default(),
                time_controls: TIME_CONTROLS,
                variants: VARIANTS,
                extra: EXTRA,
                player_scoped: true,
                supports_rated: true,
            },
            // chess.com's PubAPI has no broadcast/relay endpoint.
            TrackerSpec::BroadcastGames { .. } => ProviderCapabilities::default(),
        }
    }

    fn seed_cursor(&self, now_ms: i64) -> String {
        serde_json::to_string(&ChessComCursor {
            since_ms: Some(now_ms),
            last_url: None,
        })
        .unwrap_or_default()
    }

    fn fetch(
        &self,
        spec: &TrackerSpec,
        cursor: Option<&str>,
        page_cap: Option<u32>,
        transport: &dyn HttpTransport,
    ) -> Result<FetchResult> {
        let TrackerSpec::PlayerGames { username, filters } = spec else {
            return Err(crate::ChessBrowserError::Tracker(
                "chess.com does not support broadcast trackers".into(),
            ));
        };
        let cursor = parse_cursor(cursor);
        let page_cap = page_cap.map(|cap| cap as usize).unwrap_or(usize::MAX);

        // The cursor frontier and an explicit `--since` combine: a resume
        // never looks earlier than the last imported game.
        let since = match (filters.since, cursor.since_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };

        let archives_url = format!("{API_BASE}/{}/games/archives", percent_encode(username));
        let body = get_json(transport, &archives_url, username)?;
        let archives: ChessComArchives = serde_json::from_str(&body).map_err(|error| {
            crate::ChessBrowserError::Tracker(format!(
                "chess.com returned unexpected archives JSON: {error}"
            ))
        })?;

        let start_index = start_archive_index(&archives.archives, since);
        let mut games = Vec::new();
        let mut last_seen: Option<ChessComCursor> = None;
        // While resuming, the boundary game and everything before it in its
        // end-time second were already imported; skip them by identity.
        let mut boundary = cursor.last_url.clone();

        for archive_url in archives.archives.get(start_index..).unwrap_or(&[]) {
            if games.len() >= page_cap {
                break;
            }
            // An archive that starts after `until` cannot contribute a match,
            // and neither can later ones.
            if let Some(until) = filters.until
                && archive_start_ms(archive_url).is_some_and(|start| start > until)
            {
                break;
            }

            let body = get_json(transport, archive_url, username)?;
            let archive: ChessComArchive = serde_json::from_str(&body).map_err(|error| {
                crate::ChessBrowserError::Tracker(format!(
                    "chess.com returned unexpected archive JSON for {archive_url}: {error}"
                ))
            })?;

            for game in archive.games {
                if games.len() >= page_cap {
                    break;
                }
                let end_ms = game.end_time.map(|secs| secs.saturating_mul(1000));
                if let Some(since) = since
                    && let Some(end) = end_ms
                {
                    if end < since {
                        continue;
                    }
                    if end == since
                        && let Some(want) = boundary.as_deref()
                    {
                        if game.url == want {
                            boundary = None;
                        }
                        continue;
                    }
                }

                last_seen = Some(ChessComCursor {
                    since_ms: end_ms.or(since),
                    last_url: Some(game.url.clone()),
                });
                let meta = game.meta();
                let Some(pgn) = game.pgn.filter(|pgn| !pgn.is_empty()) else {
                    continue;
                };
                games.push(ExternalGame {
                    external_id: game.url,
                    pgn,
                    meta,
                });
            }
        }

        // A full page may have more behind it; a short page means every
        // matching archive was consumed.
        let next_cursor = if games.len() >= page_cap {
            last_seen.map(|cursor| serde_json::to_string(&cursor).unwrap_or_default())
        } else {
            None
        };
        Ok(FetchResult { games, next_cursor })
    }
}

fn get_json(transport: &dyn HttpTransport, url: &str, username: &str) -> Result<String> {
    let user_agent = format!("{}/{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let headers = [
        ("Accept", "application/json"),
        ("User-Agent", user_agent.as_str()),
    ];
    let response = transport.get(url, &headers)?;
    if response.status != 200 {
        return Err(crate::ChessBrowserError::Tracker(format!(
            "chess.com returned HTTP {} for {url} (player '{username}' not found, or archive unavailable)",
            response.status
        )));
    }
    Ok(response.body)
}

fn variant_from_rules(rules: &str) -> Option<Variant> {
    match rules {
        "chess" => Some(Variant::Standard),
        "chess960" => Some(Variant::Chess960),
        "crazyhouse" => Some(Variant::Crazyhouse),
        "kingofthehill" => Some(Variant::KingOfTheHill),
        "threecheck" => Some(Variant::ThreeCheck),
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct ChessComArchives {
    #[serde(default)]
    archives: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ChessComArchive {
    #[serde(default)]
    games: Vec<ChessComGame>,
}

#[derive(Debug, Deserialize)]
struct ChessComGame {
    url: String,
    #[serde(default)]
    pgn: Option<String>,
    #[serde(default)]
    rated: Option<bool>,
    #[serde(default)]
    time_class: Option<String>,
    #[serde(default)]
    rules: Option<String>,
    #[serde(default)]
    end_time: Option<i64>,
    #[serde(default)]
    white: Option<ChessComPlayer>,
    #[serde(default)]
    black: Option<ChessComPlayer>,
}

impl ChessComGame {
    fn meta(&self) -> GameMeta {
        GameMeta {
            time_control: self.time_class.as_deref().and_then(TimeControl::parse),
            variant: self.rules.as_deref().and_then(variant_from_rules),
            rated: self.rated,
            white: self
                .white
                .as_ref()
                .and_then(|player| player.username.clone()),
            black: self
                .black
                .as_ref()
                .and_then(|player| player.username.clone()),
            created_at_ms: self.end_time.map(|secs| secs.saturating_mul(1000)),
        }
    }
}

#[derive(Debug, Deserialize)]
struct ChessComPlayer {
    #[serde(default)]
    username: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ChessComCursor {
    #[serde(default)]
    since_ms: Option<i64>,
    #[serde(default)]
    last_url: Option<String>,
}

fn parse_cursor(cursor: Option<&str>) -> ChessComCursor {
    cursor
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}

/// Index of the first archive that could contain a game at/after `since`.
/// `None` means full history (start at the oldest archive).
fn start_archive_index(archives: &[String], since: Option<i64>) -> usize {
    let Some(since) = since else {
        return 0;
    };
    archives
        .iter()
        .position(|url| archive_next_month_start_ms(url).is_some_and(|next| next > since))
        .unwrap_or(archives.len())
}

/// Epoch milliseconds at the start of the archive's calendar month.
fn archive_start_ms(url: &str) -> Option<i64> {
    let (year, month) = archive_year_month(url)?;
    Some(month_start_ms(year, month))
}

/// Epoch milliseconds at the start of the month after the archive's.
fn archive_next_month_start_ms(url: &str) -> Option<i64> {
    let (year, month) = archive_year_month(url)?;
    let (year, month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    Some(month_start_ms(year, month))
}

fn archive_year_month(url: &str) -> Option<(i64, i64)> {
    let mut parts = url.rsplit('/');
    let month: i64 = parts.next()?.parse().ok()?;
    let year: i64 = parts.next()?.parse().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

fn month_start_ms(year: i64, month: i64) -> i64 {
    days_from_civil(year, month, 1) * 86_400_000
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`), avoiding a date-time dependency for the month math.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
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
    use crate::tracker::model::GameFilters;
    use crate::tracker::provider::HttpResponse;
    use crate::types::Color;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Serves canned responses keyed by exact URL and records the requests.
    struct RoutingTransport {
        routes: HashMap<String, HttpResponse>,
        seen: Mutex<Vec<String>>,
    }

    impl RoutingTransport {
        fn new(routes: &[(&str, &str)]) -> Self {
            let routes = routes
                .iter()
                .map(|(url, body)| {
                    (
                        (*url).to_string(),
                        HttpResponse {
                            status: 200,
                            retry_after_secs: None,
                            body: (*body).to_string(),
                        },
                    )
                })
                .collect();
            Self {
                routes,
                seen: Mutex::new(Vec::new()),
            }
        }

        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl HttpTransport for RoutingTransport {
        fn get(&self, url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
            self.seen.lock().unwrap().push(url.to_string());
            Ok(self.routes.get(url).cloned().unwrap_or(HttpResponse {
                status: 404,
                retry_after_secs: None,
                body: String::new(),
            }))
        }
    }

    fn archives_url(username: &str) -> String {
        format!("{API_BASE}/{username}/games/archives")
    }

    fn month_url(username: &str, year: i64, month: i64) -> String {
        format!("{API_BASE}/{username}/games/{year}/{month:02}")
    }

    fn archives_body(username: &str, months: &[(i64, i64)]) -> String {
        let urls: Vec<String> = months
            .iter()
            .map(|(year, month)| month_url(username, *year, *month))
            .collect();
        serde_json::json!({ "archives": urls }).to_string()
    }

    fn game(
        url: &str,
        end_time: i64,
        time_class: &str,
        rules: &str,
        rated: bool,
        white: &str,
        black: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "url": url,
            "end_time": end_time,
            "time_class": time_class,
            "rules": rules,
            "rated": rated,
            "white": { "username": white },
            "black": { "username": black },
            "pgn": format!("[White \"{white}\"]\n[Black \"{black}\"]\n\n1. e4 e5 *"),
        })
    }

    fn month_body(games: Vec<serde_json::Value>) -> String {
        serde_json::json!({ "games": games }).to_string()
    }

    #[test]
    fn capabilities_are_client_side_only() {
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let capabilities = CHESSCOM.capabilities(&spec);
        assert!(capabilities.supports_incremental);
        assert_eq!(capabilities.server_side, FilterSupport::default());
        assert!(capabilities.time_controls.contains(&TimeControl::Blitz));
        assert!(!capabilities.time_controls.contains(&TimeControl::Classical));
        assert!(
            !capabilities
                .time_controls
                .contains(&TimeControl::UltraBullet)
        );
        assert!(capabilities.variants.contains(&Variant::Standard));
        assert!(!capabilities.variants.contains(&Variant::Antichess));
        assert!(capabilities.extra.is_empty());
    }

    #[test]
    fn seed_cursor_starts_at_now() {
        let cursor: ChessComCursor =
            serde_json::from_str(&CHESSCOM.seed_cursor(1_700_000_000_000)).unwrap();
        assert_eq!(cursor.since_ms, Some(1_700_000_000_000));
        assert!(cursor.last_url.is_none());
    }

    #[test]
    fn maps_archive_games_and_advances() {
        let username = "alice";
        let game_url = "https://www.chess.com/game/live/12345";
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![game(
                    game_url,
                    1_700_000_000,
                    "blitz",
                    "chess",
                    true,
                    "Alice",
                    "Bob",
                )]),
            ),
        ]);
        let spec = TrackerSpec::player_games(username, GameFilters::default());
        let result = CHESSCOM.fetch(&spec, None, Some(10), &transport).unwrap();
        assert_eq!(result.games.len(), 1);
        let external = &result.games[0];
        assert_eq!(external.external_id, game_url);
        assert_eq!(external.meta.time_control, Some(TimeControl::Blitz));
        assert_eq!(external.meta.variant, Some(Variant::Standard));
        assert_eq!(external.meta.rated, Some(true));
        assert_eq!(external.meta.white.as_deref(), Some("Alice"));
        assert_eq!(external.meta.black.as_deref(), Some("Bob"));
        assert_eq!(external.meta.created_at_ms, Some(1_700_000_000_000));
        assert!(result.next_cursor.is_none());
    }

    #[test]
    fn resumes_within_an_archive_by_boundary_url() {
        let username = "alice";
        let g1 = "https://www.chess.com/game/live/1";
        let g2 = "https://www.chess.com/game/live/2";
        let g3 = "https://www.chess.com/game/live/3";
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![
                    game(g1, 100, "blitz", "chess", true, "Alice", "Bob"),
                    game(g2, 200, "blitz", "chess", true, "Alice", "Bob"),
                    game(g3, 300, "blitz", "chess", true, "Alice", "Bob"),
                ]),
            ),
        ]);
        let spec = TrackerSpec::player_games(username, GameFilters::default());
        let cursor = serde_json::to_string(&ChessComCursor {
            since_ms: Some(200_000),
            last_url: Some(g2.into()),
        })
        .unwrap();
        let result = CHESSCOM
            .fetch(&spec, Some(&cursor), Some(10), &transport)
            .unwrap();
        assert_eq!(result.games.len(), 1);
        assert_eq!(result.games[0].external_id, g3);
    }

    #[test]
    fn tops_up_across_months_to_fill_a_page() {
        let username = "alice";
        let jan1 = "https://www.chess.com/game/live/10";
        let jan2 = "https://www.chess.com/game/live/11";
        let feb1 = "https://www.chess.com/game/live/20";
        let feb2 = "https://www.chess.com/game/live/21";
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1), (2024, 2)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![
                    game(jan1, 100, "blitz", "chess", true, "Alice", "Bob"),
                    game(jan2, 200, "blitz", "chess", true, "Alice", "Bob"),
                ]),
            ),
            (
                &month_url(username, 2024, 2),
                &month_body(vec![
                    game(feb1, 300, "rapid", "chess", true, "Alice", "Bob"),
                    game(feb2, 400, "rapid", "chess", true, "Alice", "Bob"),
                ]),
            ),
        ]);
        let spec = TrackerSpec::player_games(username, GameFilters::default());
        let first = CHESSCOM.fetch(&spec, None, Some(3), &transport).unwrap();
        assert_eq!(first.games.len(), 3);
        assert_eq!(
            first
                .games
                .iter()
                .map(|game| game.external_id.as_str())
                .collect::<Vec<_>>(),
            vec![jan1, jan2, feb1]
        );
        let cursor: ChessComCursor =
            serde_json::from_str(first.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(cursor.since_ms, Some(300_000));
        assert_eq!(cursor.last_url.as_deref(), Some(feb1));

        let second = CHESSCOM
            .fetch(&spec, first.next_cursor.as_deref(), Some(3), &transport)
            .unwrap();
        assert_eq!(second.games.len(), 1);
        assert_eq!(second.games[0].external_id, feb2);
        assert!(second.next_cursor.is_none());
    }

    #[test]
    fn until_caps_the_archive_range() {
        let username = "alice";
        let until_jan_end = month_start_ms(2024, 2) - 1;
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1), (2024, 2), (2024, 3)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![game(
                    "https://www.chess.com/game/live/1",
                    100,
                    "blitz",
                    "chess",
                    true,
                    "Alice",
                    "Bob",
                )]),
            ),
        ]);
        let spec = TrackerSpec::player_games(
            username,
            GameFilters {
                until: Some(until_jan_end),
                ..GameFilters::default()
            },
        );
        let result = CHESSCOM.fetch(&spec, None, Some(10), &transport).unwrap();
        assert_eq!(result.games.len(), 1);
        assert!(result.next_cursor.is_none());
        assert!(
            transport
                .seen()
                .iter()
                .all(|url| !url.contains("/2024/02") && !url.contains("/2024/03")),
            "fetched archives past the until month: {:?}",
            transport.seen()
        );
    }

    #[test]
    fn unknown_player_errors() {
        let transport = RoutingTransport::new(&[]);
        let spec = TrackerSpec::player_games("nobody", GameFilters::default());
        assert!(CHESSCOM.fetch(&spec, None, Some(10), &transport).is_err());
    }

    #[test]
    fn missing_pgn_is_skipped_without_stalling() {
        let username = "alice";
        let mut without_pgn = game(
            "https://www.chess.com/game/live/1",
            100,
            "blitz",
            "chess",
            true,
            "Alice",
            "Bob",
        );
        without_pgn["pgn"] = serde_json::Value::Null;
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![
                    without_pgn,
                    game(
                        "https://www.chess.com/game/live/2",
                        200,
                        "blitz",
                        "chess",
                        true,
                        "Alice",
                        "Bob",
                    ),
                ]),
            ),
        ]);
        let spec = TrackerSpec::player_games(username, GameFilters::default());
        let result = CHESSCOM.fetch(&spec, None, Some(10), &transport).unwrap();
        assert_eq!(result.games.len(), 1);
        assert!(result.next_cursor.is_none());
    }

    #[test]
    fn maps_rules_to_variants() {
        assert_eq!(variant_from_rules("chess"), Some(Variant::Standard));
        assert_eq!(variant_from_rules("chess960"), Some(Variant::Chess960));
        assert_eq!(variant_from_rules("crazyhouse"), Some(Variant::Crazyhouse));
        assert_eq!(
            variant_from_rules("kingofthehill"),
            Some(Variant::KingOfTheHill)
        );
        assert_eq!(variant_from_rules("threecheck"), Some(Variant::ThreeCheck));
        assert_eq!(variant_from_rules("bughouse"), None);
        assert_eq!(variant_from_rules("atomic"), None);
    }

    #[test]
    fn color_filter_is_client_side_only() {
        let username = "alice";
        let transport = RoutingTransport::new(&[
            (
                &archives_url(username),
                &archives_body(username, &[(2024, 1)]),
            ),
            (
                &month_url(username, 2024, 1),
                &month_body(vec![game(
                    "https://www.chess.com/game/live/1",
                    100,
                    "blitz",
                    "chess",
                    true,
                    "Alice",
                    "Bob",
                )]),
            ),
        ]);
        let spec = TrackerSpec::player_games(
            username,
            GameFilters {
                color: Some(Color::Black),
                ..GameFilters::default()
            },
        );
        let result = CHESSCOM.fetch(&spec, None, Some(10), &transport).unwrap();
        // The adapter does not drop it; the engine's client-side pass does.
        assert_eq!(result.games.len(), 1);
    }
}
