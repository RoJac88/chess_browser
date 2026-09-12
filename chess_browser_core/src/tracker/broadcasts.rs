//! Lichess broadcast adapter: relay events (`tour` → rounds → games).
//!
//! Broadcasts expose no server-side filtering. A tour's finished games are
//! delivered as one multi-game PGN per round, so each round's PGN is split into
//! per-game slices (via [`crate::pgn::game_starts`]) and imported individually.
//! Only rounds whose `finishedAt` is set are imported: broadcast games update
//! in place until they finish, and the ingest path never replaces an existing
//! external game's content, so importing a live game would freeze a partial
//! PGN. Waiting for `finishedAt` keeps every imported round static.
//!
//! Incremental paging: the cursor remembers the round currently being consumed
//! (`round`), the last game seen in it (`last_game`, used as an identity
//! boundary within that static round), and the set of fully imported rounds
//! (`done`). A fetch keeps pulling finished rounds until the page is full.

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::types::{ExternalGame, GameMeta, GameResult, Variant};

use super::model::TrackerSpec;
use super::provider::{
    FetchResult, FilterSupport, HttpTransport, ProviderCapabilities,
};

const API_BASE: &str = "https://lichess.org/api/broadcast";

/// Broadcast PGNs do not carry a `TimeControl` tag, so no speed filter is
/// representable. Variants come from the PGN `Variant` tag.
const VARIANTS: &[Variant] = &[
    Variant::Standard,
    Variant::Chess960,
    Variant::Crazyhouse,
    Variant::KingOfTheHill,
    Variant::ThreeCheck,
];

/// What the Lichess broadcast resource can do. There is no server-side
/// filtering, and broadcasts have no single target player / rating, so the
/// neutral `color`, `opponent` and `rated` filters are rejected.
pub(crate) fn capabilities() -> ProviderCapabilities {
    ProviderCapabilities {
        supports_incremental: true,
        server_side: FilterSupport::default(),
        time_controls: &[],
        variants: VARIANTS,
        extra: &[],
        player_scoped: false,
        supports_rated: false,
    }
}

/// Normalizes a broadcast reference into a Lichess tour id: accepts a bare
/// 8-character id or a `lichess.org/broadcast/...` URL (tour or round URL).
pub fn normalize_broadcast_id(input: &str) -> Option<String> {
    let input = input.trim();
    if is_broadcast_id(input) {
        return Some(input.to_string());
    }
    let rest = input.split("/broadcast/").nth(1)?;
    rest.split('/')
        .find(|segment| is_broadcast_id(segment))
        .map(str::to_string)
}

fn is_broadcast_id(value: &str) -> bool {
    value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(crate) fn fetch(
    spec: &TrackerSpec,
    cursor: Option<&str>,
    page_cap: Option<u32>,
    transport: &dyn HttpTransport,
) -> Result<FetchResult> {
    let TrackerSpec::BroadcastGames { broadcast, .. } = spec else {
        return Err(crate::ChessBrowserError::Tracker(
            "broadcast adapter called with a non-broadcast spec".into(),
        ));
    };
    let tour_id = normalize_broadcast_id(broadcast).ok_or_else(|| {
        crate::ChessBrowserError::Tracker(format!(
            "invalid broadcast '{broadcast}' (expected an 8-character id or lichess.org/broadcast URL)"
        ))
    })?;
    let page_cap = page_cap.map(|cap| cap as usize).unwrap_or(usize::MAX);

    let tour_url = format!("{API_BASE}/{tour_id}");
    let body = get(transport, &tour_url, "application/json")?;
    let tour: TourDetail = serde_json::from_str(&body).map_err(|error| {
        crate::ChessBrowserError::Tracker(format!(
            "lichess returned unexpected broadcast JSON for {tour_id}: {error}"
        ))
    })?;

    let before = parse_cursor(cursor);
    let original_done = before.done.clone();
    let mut cursor = before;
    let mut done: Vec<String> = cursor.done.clone();
    let mut games: Vec<ExternalGame> = Vec::new();

    'outer: for round in &tour.rounds {
        if games.len() >= page_cap {
            break;
        }
        if done.iter().any(|id| id == &round.id) {
            continue;
        }
        // Only static, finished rounds are imported.
        if round.finished_at.is_none() {
            continue;
        }
        let round_url = format!("{API_BASE}/round/{}.pgn", round.id);
        let pgn = get(transport, &round_url, "application/x-chess-pgn")?;
        let parsed = parse_round_games(&pgn, &round.id, round.starts_at.unwrap_or(0))?;

        // When resuming mid-round, skip through the last game seen (inclusive).
        let mut boundary = (cursor.round.as_deref() == Some(round.id.as_str()))
            .then(|| cursor.last_game.clone())
            .flatten();
        for game in parsed {
            if games.len() >= page_cap {
                break 'outer;
            }
            if let Some(want) = boundary.as_deref() {
                if game.external_id == want {
                    boundary = None;
                }
                continue;
            }
            cursor.round = Some(round.id.clone());
            cursor.last_game = Some(game.external_id.clone());
            games.push(game);
        }
        // The round was consumed to the end: it is now static and complete.
        done.push(round.id.clone());
        cursor.round = None;
        cursor.last_game = None;
    }

    cursor.done = done;
    // Persist whenever state advanced (a completed round or a mid-round
    // frontier). A full page also sets the frontier, so `changed` covers it.
    let changed = cursor.done != original_done
        || cursor.round.is_some()
        || cursor.last_game.is_some();
    let next_cursor =
        changed.then(|| serde_json::to_string(&cursor).unwrap_or_default());
    Ok(FetchResult { games, next_cursor })
}

fn parse_round_games(pgn: &str, round_id: &str, starts_at: i64) -> Result<Vec<ExternalGame>> {
    let bytes = pgn.as_bytes();
    let starts = crate::pgn::game_starts(bytes);
    let mut games = Vec::new();
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(bytes.len());
        let slice = &bytes[*start..end];
        if slice.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let (mut parsed, _errors) = crate::pgn::collect_games_bytes(slice)?;
        let Some(game) = parsed.pop() else {
            continue;
        };
        let finished = matches!(
            game.tags.result,
            Some(GameResult::WhiteWins | GameResult::BlackWins | GameResult::Draw)
        );
        if !finished || game.moves.is_empty() {
            continue;
        }
        let external_id = raw_tag(&game.raw_tags, "GameURL")
            .map(str::to_string)
            .unwrap_or_else(|| format!("{round_id}/{index}"));
        let meta = GameMeta {
            time_control: None,
            variant: raw_tag(&game.raw_tags, "Variant").and_then(variant_from_tag),
            rated: None,
            white: game.tags.white.clone(),
            black: game.tags.black.clone(),
            created_at_ms: Some(starts_at),
        };
        games.push(ExternalGame {
            external_id,
            pgn: String::from_utf8_lossy(slice).trim().to_string(),
            meta,
        });
    }
    Ok(games)
}

fn raw_tag<'a>(tags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    tags.iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// PGN variant tags use display casing/spaces ("King of the Hill",
/// "Three-check"); [`Variant::parse`] expects a Lichess-style token.
fn variant_from_tag(value: &str) -> Option<Variant> {
    let normalized = value.trim().to_ascii_lowercase().replace(' ', "-");
    Variant::parse(&normalized)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BroadcastCursor {
    #[serde(default)]
    round: Option<String>,
    #[serde(default)]
    last_game: Option<String>,
    #[serde(default)]
    done: Vec<String>,
}

fn parse_cursor(cursor: Option<&str>) -> BroadcastCursor {
    cursor
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}

fn get(transport: &dyn HttpTransport, url: &str, accept: &str) -> Result<String> {
    let user_agent = format!(
        "{}/{}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    let mut headers: Vec<(&str, &str)> =
        vec![("Accept", accept), ("User-Agent", user_agent.as_str())];
    let token = std::env::var("LICHESS_TOKEN").ok();
    let auth;
    if let Some(token) = token.as_deref().filter(|token| !token.is_empty()) {
        auth = format!("Bearer {token}");
        headers.push(("Authorization", auth.as_str()));
    }
    let response = transport.get(url, &headers)?;
    if response.status != 200 {
        return Err(crate::ChessBrowserError::Tracker(format!(
            "lichess returned HTTP {} for {url}",
            response.status
        )));
    }
    Ok(response.body)
}

// ─── Discovery ──────────────────────────────────────────────────────────────

/// One round preview for broadcast discovery cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastRoundSummary {
    pub id: String,
    pub name: String,
    pub url: String,
    pub starts_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub ongoing: bool,
}

/// One broadcast preview for `tracker list-broadcasts` and the GUI picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastSummary {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub url: String,
    /// Total rounds, when known. Search previews only carry the last round,
    /// so this is `None` there.
    pub rounds: Option<usize>,
    pub finished_rounds: usize,
    /// True when at least one round has not finished yet.
    pub active: bool,
    pub starts_at: Option<i64>,
    /// Tier of the official broadcast (higher is more prominent), when known.
    pub tier: Option<u32>,
    /// Thumbnail URL served by Lichess image CDN, when present.
    pub image: Option<String>,
    /// Tour dates (`tour.dates`), epoch milliseconds.
    pub dates: Vec<i64>,
    /// Grouping label shared by split tours (e.g. Olympiad sections).
    pub group: Option<String>,
    /// Event format from `tour.info.format` (e.g. "11-round swiss").
    pub format: Option<String>,
    /// Human time control from `tour.info.tc`.
    pub time_control: Option<String>,
    /// Venue from `tour.info.location`.
    pub location: Option<String>,
    /// Featured players from `tour.info.players`.
    pub players: Option<String>,
    /// Per-round detail for cards and future expansion. Search previews
    /// carry at most one entry; official listings carry all rounds.
    pub rounds_detail: Vec<BroadcastRoundSummary>,
}

/// One page of the `/api/broadcast/top` browse interface: active events
/// (page 1 only) plus the requested past page with navigation cursors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopBroadcastsPage {
    pub active: Vec<BroadcastSummary>,
    pub past: Vec<BroadcastSummary>,
    pub current_page: u32,
    pub next_page: Option<u32>,
    pub previous_page: Option<u32>,
}

/// Lists official broadcasts (active first, then recently finished), or, when
/// `query` is set, searches recent official broadcasts by name.
pub fn list_broadcasts(
    query: Option<&str>,
    limit: usize,
    transport: &dyn HttpTransport,
) -> Result<Vec<BroadcastSummary>> {
    let limit = limit.max(1);
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        let url = format!(
            "{API_BASE}/search?q={}&page=1",
            percent_encode(query)
        );
        let body = get(transport, &url, "application/json")?;
        let page: SearchPage = serde_json::from_str(&body).map_err(|error| {
            crate::ChessBrowserError::Tracker(format!(
                "lichess returned unexpected broadcast search JSON: {error}"
            ))
        })?;
        return Ok(page
            .current_page_results
            .into_iter()
            .map(summary_from_item)
            .take(limit)
            .collect());
    }

    let url = format!("{API_BASE}?nb={}", limit.min(100));
    let body = get(transport, &url, "application/x-ndjson")?;
    let mut summaries = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(item) = serde_json::from_str::<BroadcastItem>(line) {
            summaries.push(summary_from_item(item));
        }
        if summaries.len() >= limit {
            break;
        }
    }
    Ok(summaries)
}

fn summary_from_item(item: BroadcastItem) -> BroadcastSummary {
    let full_listing = !item.rounds.is_empty();
    let rounds = if full_listing {
        item.rounds
    } else {
        item.round.into_iter().collect::<Vec<_>>()
    };
    let finished_rounds = rounds
        .iter()
        .filter(|round| round.finished_at.is_some() || round.finished.unwrap_or(false))
        .count();
    let active = rounds
        .iter()
        .any(|round| round.finished_at.is_none() && !round.finished.unwrap_or(false));
    let starts_at = rounds
        .iter()
        .filter_map(|round| round.starts_at)
        .min()
        .or_else(|| item.tour.dates.first().copied());
    let rounds_detail = rounds
        .iter()
        .map(|round| BroadcastRoundSummary {
            id: round.id.clone().unwrap_or_default(),
            name: round.name.clone().unwrap_or_default(),
            url: round.url.clone().unwrap_or_default(),
            starts_at: round.starts_at,
            finished_at: round.finished_at,
            ongoing: round.ongoing.unwrap_or(false),
        })
        .collect();
    BroadcastSummary {
        id: item.tour.id,
        name: item.tour.name,
        slug: item.tour.slug,
        url: item.tour.url,
        rounds: full_listing.then_some(rounds.len()),
        finished_rounds,
        active,
        starts_at,
        tier: item.tour.tier,
        image: item.tour.image,
        dates: item.tour.dates,
        group: item.group,
        format: item.tour.info.as_ref().and_then(|info| info.format.clone()),
        time_control: item.tour.info.as_ref().and_then(|info| info.tc.clone()),
        location: item.tour.info.as_ref().and_then(|info| info.location.clone()),
        players: item.tour.info.as_ref().and_then(|info| info.players.clone()),
        rounds_detail,
    }
}

/// Paginated browse matching `https://lichess.org/broadcast`: active events
/// plus one page of past events with navigation cursors.
pub fn list_top_broadcasts(
    page: u32,
    transport: &dyn HttpTransport,
) -> Result<TopBroadcastsPage> {
    let page = page.clamp(1, 20);
    let url = format!("{API_BASE}/top?page={page}");
    let body = get(transport, &url, "application/json")?;
    let response: TopResponse = serde_json::from_str(&body).map_err(|error| {
        crate::ChessBrowserError::Tracker(format!(
            "lichess returned unexpected broadcast top JSON: {error}"
        ))
    })?;
    Ok(TopBroadcastsPage {
        active: response
            .active
            .into_iter()
            .map(summary_from_item)
            .collect(),
        past: response
            .past
            .current_page_results
            .into_iter()
            .map(summary_from_item)
            .collect(),
        current_page: response.past.current_page.unwrap_or(page),
        next_page: response.past.next_page,
        previous_page: response.past.previous_page,
    })
}

#[derive(Debug, Deserialize)]
struct TourDetail {
    #[serde(default)]
    rounds: Vec<BroadcastRoundInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BroadcastRoundInfo {
    id: String,
    #[serde(default)]
    finished_at: Option<i64>,
    #[serde(default)]
    starts_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPage {
    #[serde(default)]
    current_page_results: Vec<BroadcastItem>,
}

/// A broadcast list item, covering both the official NDJSON shape (`rounds`)
/// and the search/preview shape with a single `round`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BroadcastItem {
    tour: BroadcastTour,
    #[serde(default)]
    rounds: Vec<BroadcastRound>,
    #[serde(default)]
    round: Option<BroadcastRound>,
    #[serde(default)]
    group: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BroadcastTour {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    dates: Vec<i64>,
    #[serde(default)]
    tier: Option<u32>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    info: Option<BroadcastTourInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct BroadcastTourInfo {
    #[serde(default)]
    format: Option<String>,
    #[serde(default, rename = "tc")]
    tc: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    players: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BroadcastRound {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    finished: Option<bool>,
    #[serde(default)]
    ongoing: Option<bool>,
    #[serde(default)]
    finished_at: Option<i64>,
    #[serde(default)]
    starts_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TopResponse {
    #[serde(default)]
    active: Vec<BroadcastItem>,
    #[serde(default)]
    past: PastPage,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PastPage {
    #[serde(default)]
    current_page_results: Vec<BroadcastItem>,
    #[serde(default)]
    current_page: Option<u32>,
    #[serde(default)]
    next_page: Option<u32>,
    #[serde(default)]
    previous_page: Option<u32>,
}

/// Minimal RFC 3986 unreserved-set percent encoding for the search query.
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
    use crate::tracker::provider::{HttpResponse, validate_filters};
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct RoutingTransport {
        routes: HashMap<String, HttpResponse>,
        seen: Mutex<Vec<String>>,
    }

    impl RoutingTransport {
        fn new(routes: &[(&str, &str)]) -> Self {
            Self {
                routes: routes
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
                    .collect(),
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

    fn tour_url(id: &str) -> String {
        format!("{API_BASE}/{id}")
    }

    fn round_url(id: &str) -> String {
        format!("{API_BASE}/round/{id}.pgn")
    }

    fn tour_body(rounds: &[(&str, Option<i64>)]) -> String {
        let rounds: Vec<serde_json::Value> = rounds
            .iter()
            .map(|(id, finished)| {
                serde_json::json!({
                    "id": id,
                    "startsAt": 1_700_000_000_000i64,
                    "finishedAt": finished,
                })
            })
            .collect();
        serde_json::json!({ "rounds": rounds }).to_string()
    }

    /// Builds a multi-game broadcast round PGN (one game per `(id, result)`).
    fn round_pgn(round_id: &str, games: &[(&str, &str)]) -> String {
        let mut out = String::new();
        for (id, result) in games {
            out.push_str(&format!(
                "[Event \"Test\"]\n\
                 [Site \"Venue\"]\n\
                 [GameURL \"https://lichess.org/broadcast/test-tour/round/{round_id}/{id}\"]\n\
                 [White \"White {id}\"]\n\
                 [Black \"Black {id}\"]\n\
                 [Result \"{result}\"]\n\
                 [Variant \"Standard\"]\n\
                 [UTCDate \"2026.09.05\"]\n\
                 [UTCTime \"10:00:00\"]\n\n\
                 1. e4 e5 {result}\n\n"
            ));
        }
        out
    }

    #[test]
    fn normalizes_ids_and_urls() {
        assert_eq!(normalize_broadcast_id("AbCd1234"), Some("AbCd1234".into()));
        assert_eq!(
            normalize_broadcast_id("https://lichess.org/broadcast/my-event/AbCd1234"),
            Some("AbCd1234".into())
        );
        assert_eq!(
            normalize_broadcast_id("https://lichess.org/broadcast/slug/round-1/AbCd1234/Rd123456"),
            Some("AbCd1234".into())
        );
        assert_eq!(normalize_broadcast_id("not-an-id"), None);
        assert_eq!(normalize_broadcast_id("https://lichess.org/broadcast/x/short"), None);
    }

    #[test]
    fn capabilities_are_client_side_and_playerless() {
        let capabilities = capabilities();
        assert!(capabilities.supports_incremental);
        assert_eq!(capabilities.server_side, FilterSupport::default());
        assert!(capabilities.time_controls.is_empty());
        assert!(!capabilities.player_scoped);
        assert!(!capabilities.supports_rated);
    }

    #[test]
    fn validate_rejects_unsupported_broadcast_filters() {
        let capabilities = capabilities();
        let rated = GameFilters {
            rated: Some(true),
            ..GameFilters::default()
        };
        assert!(validate_filters(&TrackerSpec::broadcast_games("AbCd1234", rated), &capabilities).is_err());

        let color = GameFilters {
            color: Some(crate::types::Color::White),
            ..GameFilters::default()
        };
        assert!(validate_filters(&TrackerSpec::broadcast_games("AbCd1234", color), &capabilities).is_err());

        let opponent = GameFilters {
            opponent: Some("alice".into()),
            ..GameFilters::default()
        };
        assert!(validate_filters(&TrackerSpec::broadcast_games("AbCd1234", opponent), &capabilities).is_err());

        let speed = GameFilters {
            time_controls: vec![crate::types::TimeControl::Blitz],
            ..GameFilters::default()
        };
        assert!(validate_filters(&TrackerSpec::broadcast_games("AbCd1234", speed), &capabilities).is_err());

        let variant = GameFilters {
            variants: vec![Variant::Standard],
            ..GameFilters::default()
        };
        assert!(validate_filters(&TrackerSpec::broadcast_games("AbCd1234", variant), &capabilities).is_ok());
    }

    #[test]
    fn imports_finished_rounds_and_maps_meta() {
        let transport = RoutingTransport::new(&[
            (&tour_url("AbCd1234"), &tour_body(&[("r1", Some(1_700_000_100_000))])),
            (
                &round_url("r1"),
                &round_pgn("r1", &[("g1", "1-0"), ("g2", "1/2-1/2")]),
            ),
        ]);
        let spec = TrackerSpec::broadcast_games("AbCd1234", GameFilters::default());
        let result = fetch(&spec, None, Some(10), &transport).unwrap();
        assert_eq!(result.games.len(), 2);
        assert_eq!(
            result.games[0].external_id,
            "https://lichess.org/broadcast/test-tour/round/r1/g1"
        );
        assert_eq!(result.games[0].meta.variant, Some(Variant::Standard));
        assert_eq!(result.games[0].meta.white.as_deref(), Some("White g1"));
        assert_eq!(result.games[0].meta.black.as_deref(), Some("Black g1"));
        assert_eq!(result.games[0].meta.created_at_ms, Some(1_700_000_000_000));
        let cursor: BroadcastCursor =
            serde_json::from_str(result.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(cursor.done, vec!["r1".to_string()]);
        assert!(cursor.round.is_none());
    }

    #[test]
    fn skips_unfinished_rounds() {
        let transport = RoutingTransport::new(&[
            (
                &tour_url("AbCd1234"),
                &tour_body(&[("r1", Some(1)), ("r2", None)]),
            ),
            (&round_url("r1"), &round_pgn("r1", &[("g1", "1-0")])),
            (&round_url("r2"), &round_pgn("r2", &[("g2", "1-0")])),
        ]);
        let spec = TrackerSpec::broadcast_games("AbCd1234", GameFilters::default());
        let result = fetch(&spec, None, Some(10), &transport).unwrap();
        assert_eq!(result.games.len(), 1);
        assert!(
            transport
                .seen()
                .iter()
                .all(|url| !url.contains("/r2")),
            "unfinished round was fetched: {:?}",
            transport.seen()
        );
    }

    #[test]
    fn pages_across_rounds_and_resumes() {
        let transport = RoutingTransport::new(&[
            (
                &tour_url("AbCd1234"),
                &tour_body(&[("r1", Some(1)), ("r2", Some(2))]),
            ),
            (
                &round_url("r1"),
                &round_pgn("r1", &[("a1", "1-0"), ("a2", "1-0")]),
            ),
            (
                &round_url("r2"),
                &round_pgn("r2", &[("b1", "1-0"), ("b2", "1-0")]),
            ),
        ]);
        let spec = TrackerSpec::broadcast_games("AbCd1234", GameFilters::default());
        let first = fetch(&spec, None, Some(3), &transport).unwrap();
        assert_eq!(first.games.len(), 3);
        let cursor: BroadcastCursor =
            serde_json::from_str(first.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(cursor.done, vec!["r1".to_string()]);
        assert_eq!(cursor.round.as_deref(), Some("r2"));
        assert!(cursor.last_game.as_deref().unwrap().ends_with("/b1"));

        let second = fetch(&spec, first.next_cursor.as_deref(), Some(3), &transport).unwrap();
        assert_eq!(second.games.len(), 1);
        assert!(second.games[0].external_id.ends_with("/b2"));
        let cursor: BroadcastCursor =
            serde_json::from_str(second.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(cursor.done, vec!["r1".to_string(), "r2".to_string()]);

        let third = fetch(&spec, second.next_cursor.as_deref(), Some(3), &transport).unwrap();
        assert!(third.games.is_empty());
        assert!(third.next_cursor.is_none());
    }

    #[test]
    fn parses_official_listing() {
        let body = serde_json::json!({
            "tour": {
                "id": "AbCd1234",
                "name": "Test Cup",
                "slug": "test-cup",
                "url": "https://lichess.org/broadcast/test-cup/AbCd1234",
                "dates": [1_700_000_000_000i64]
            },
            "rounds": [
                {"id": "r1", "startsAt": 1_700_000_000_000i64, "finishedAt": 1_700_000_100_000i64},
                {"id": "r2", "startsAt": 1_700_000_200_000i64}
            ]
        })
        .to_string();
        let transport = RoutingTransport::new(&[
            (
                &format!("{API_BASE}?nb=20"),
                body.as_str(),
            ),
        ]);
        let list = list_broadcasts(None, 20, &transport).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "AbCd1234");
        assert_eq!(list[0].rounds, Some(2));
        assert_eq!(list[0].finished_rounds, 1);
        assert!(list[0].active);
    }

    #[test]
    fn searches_broadcasts() {
        let body = serde_json::json!({
            "currentPageResults": [{
                "tour": {
                    "id": "ZzZz9999",
                    "name": "Search Cup",
                    "slug": "search-cup",
                    "url": "https://lichess.org/broadcast/search-cup/ZzZz9999"
                },
                "round": {"id": "r1", "startsAt": 1_700_000_000_000i64, "finishedAt": 1_700_000_100_000i64}
            }]
        })
        .to_string();
        let transport =
            RoutingTransport::new(&[(&format!("{API_BASE}/search?q=search&page=1"), body.as_str())]);
        let list = list_broadcasts(Some("search"), 20, &transport).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "ZzZz9999");
        assert_eq!(list[0].rounds, None);
        assert!(!list[0].active);
    }

    #[test]
    fn missing_tour_errors() {
        let transport = RoutingTransport::new(&[]);
        let spec = TrackerSpec::broadcast_games("AbCd1234", GameFilters::default());
        assert!(fetch(&spec, None, Some(10), &transport).is_err());
    }

    #[test]
    fn parses_rich_official_fields() {
        let body = serde_json::json!({
            "tour": {
                "id": "AbCd1234",
                "name": "Rich Cup",
                "slug": "rich-cup",
                "url": "https://lichess.org/broadcast/rich-cup/AbCd1234",
                "tier": 5,
                "dates": [1_700_000_000_000i64],
                "image": "https://image.lichess1.org/display?fmt=webp&w=800",
                "info": {
                    "format": "11-round swiss",
                    "tc": "90 min + 30 sec",
                    "location": "Samarkand, Uzbekistan",
                    "players": "Caruana, So"
                }
            },
            "group": "Rich Group",
            "rounds": [
                {"id": "r1", "name": "Round 1", "url": "https://lichess.org/broadcast/x/round-1/r1",
                 "startsAt": 1_700_000_000_000i64, "finishedAt": 1_700_000_100_000i64, "finished": true},
                {"id": "r2", "name": "Round 2", "url": "https://lichess.org/broadcast/x/round-2/r2",
                 "startsAt": 1_700_000_200_000i64, "ongoing": true}
            ]
        })
        .to_string();
        let transport = RoutingTransport::new(&[
            (&format!("{API_BASE}?nb=20"), body.as_str()),
        ]);
        let list = list_broadcasts(None, 20, &transport).unwrap();
        assert_eq!(list.len(), 1);
        let entry = &list[0];
        assert_eq!(entry.tier, Some(5));
        assert!(entry.image.as_deref().unwrap().contains("lichess1.org"));
        assert_eq!(entry.group.as_deref(), Some("Rich Group"));
        assert_eq!(entry.format.as_deref(), Some("11-round swiss"));
        assert_eq!(entry.time_control.as_deref(), Some("90 min + 30 sec"));
        assert_eq!(entry.location.as_deref(), Some("Samarkand, Uzbekistan"));
        assert_eq!(entry.players.as_deref(), Some("Caruana, So"));
        assert_eq!(entry.dates, vec![1_700_000_000_000]);
        assert_eq!(entry.rounds_detail.len(), 2);
        assert_eq!(entry.rounds_detail[0].name, "Round 1");
        assert!(entry.rounds_detail[1].ongoing);
        assert!(entry.active);
    }

    #[test]
    fn lists_top_broadcasts_with_pagination() {
        let body = serde_json::json!({
            "active": [{
                "tour": {"id": "Live0001", "name": "Live Cup", "slug": "live-cup",
                         "url": "https://lichess.org/broadcast/live-cup/Live0001"},
                "round": {"id": "r1", "name": "Round 1", "startsAt": 1_700_000_000_000i64}
            }],
            "past": {
                "currentPage": 2,
                "currentPageResults": [{
                    "tour": {"id": "Past0002", "name": "Past Cup", "slug": "past-cup",
                             "url": "https://lichess.org/broadcast/past-cup/Past0002"},
                    "round": {"id": "r9", "name": "Round 9", "finishedAt": 1_700_000_100_000i64}
                }],
                "previousPage": 1,
                "nextPage": 3
            }
        })
        .to_string();
        let transport =
            RoutingTransport::new(&[(&format!("{API_BASE}/top?page=2"), body.as_str())]);
        let page = list_top_broadcasts(2, &transport).unwrap();
        assert_eq!(page.current_page, 2);
        assert_eq!(page.previous_page, Some(1));
        assert_eq!(page.next_page, Some(3));
        assert_eq!(page.active.len(), 1);
        assert_eq!(page.active[0].id, "Live0001");
        assert_eq!(page.past.len(), 1);
        assert_eq!(page.past[0].id, "Past0002");
    }
}
