//! Tracker engine: run a tracker against one associated database.
//!
//! Staleness and the cursor live on the association, so the same tracker can
//! feed several databases independently. The engine pages through the provider
//! adapter, imports each page through the CBDB external-game path (reusing
//! the normal content dedup) and advances the cursor per page, so a failure
//! resumes from the last good page instead of restarting.

use crate::types::{Color, ExternalGame, GameMeta};
use crate::{ChessBrowserError, Database, IngestOptions, Result};

use super::model::{RunOutcome, TrackerId, TrackerProgress, TrackerRunReport, TrackerSpec};
use super::provider::{FilterSupport, GameProvider, HttpTransport, validate_filters};
use super::store::TrackerStore;

/// Games requested per fetch. Bounds one HTTP response and one import batch:
/// at ~20 games/s anonymous Lichess pacing a page takes well under a minute,
/// and a failed page only ever discards its own work.
const PAGE_SIZE: u32 = 1000;

/// Safety net against a cursor that never advances.
const MAX_PAGES_PER_RUN: u32 = 10_000;

/// Shared context for running trackers: dependencies plus the clock.
/// Bundling these keeps the run entry points under the argument-count lint
/// without obscuring call sites.
pub struct RunContext<'a> {
    pub store: &'a TrackerStore,
    pub transport: &'a dyn HttpTransport,
    pub now: i64,
}

/// Runs one tracker against one database association. Returns
/// [`RunOutcome::Fresh`] without fetching when the association is not stale
/// and `force` is false.
///
/// A run pages to exhaustion (or the `--max` budget): every page is imported
/// and its cursor persisted before the next is requested, so arbitrarily large
/// histories complete in bounded requests. Progress is reported per page.
pub fn run_tracker(
    ctx: &RunContext<'_>,
    tracker_id: TrackerId,
    db: &mut Database,
    force: bool,
    provider: &dyn GameProvider,
    mut on_progress: impl FnMut(TrackerProgress) -> Result<()>,
) -> Result<TrackerRunReport> {
    let now = ctx.now;
    let tracker = ctx.store.get_tracker(tracker_id)?.ok_or_else(|| {
        crate::ChessBrowserError::Tracker(format!("tracker {tracker_id} not found"))
    })?;
    if provider.provider() != tracker.provider {
        return Err(crate::ChessBrowserError::Tracker(format!(
            "tracker '{}' uses provider {}, not {}",
            tracker.name,
            tracker.provider,
            provider.provider()
        )));
    }
    let database_path = db.path().to_path_buf();
    let association = ctx
        .store
        .get_association(tracker_id, &database_path)?
        .ok_or_else(|| {
            crate::ChessBrowserError::Tracker(format!(
                "tracker '{}' is not associated with {}",
                tracker.name,
                database_path.display()
            ))
        })?;

    if !tracker.is_stale(association.last_run_at, now, force) {
        return Ok(TrackerRunReport {
            tracker_id,
            tracker_name: tracker.name,
            database_path,
            outcome: RunOutcome::Fresh,
        });
    }

    let now_ms = now.saturating_mul(1000);
    let (totals, error) = run_paged(
        db,
        &tracker.spec,
        tracker.provider.as_str(),
        tracker_id,
        association.cursor(),
        provider,
        ctx.transport,
        now_ms,
        &mut on_progress,
    );

    match error {
        None => {
            ctx.store.record_run_success(
                tracker_id,
                &database_path,
                totals.cursor.as_deref(),
                totals.added,
                now,
            )?;
            Ok(TrackerRunReport {
                tracker_id,
                tracker_name: tracker.name,
                database_path,
                outcome: RunOutcome::Ran {
                    fetched: totals.fetched,
                    added: totals.added,
                    restored: totals.restored,
                    skipped: totals.skipped,
                    pages: totals.pages,
                },
            })
        }
        Some(error) => {
            let _ = ctx.store.record_run_error(
                tracker_id,
                &database_path,
                &error.to_string(),
                totals.cursor.as_deref(),
                now,
            );
            Err(error)
        }
    }
}

#[derive(Default)]
struct PageTotals {
    fetched: usize,
    added: u32,
    restored: u32,
    skipped: u32,
    pages: u32,
    /// Frontier through the last good page (or the seed, when nothing was
    /// fetched yet). Persisted on success and on partial failure alike.
    cursor: Option<String>,
}

/// Fetches page by page until exhaustion or the `--max` budget, importing
/// each page before requesting the next. Returns the accumulated totals, the
/// frontier, and — when a page failed — the error that stopped the run. The
/// frontier always covers the last successfully imported page, so the next
/// run resumes instead of restarting.
#[allow(clippy::too_many_arguments)]
fn run_paged(
    db: &mut Database,
    spec: &TrackerSpec,
    provider_id: &str,
    tracker_id: TrackerId,
    cursor: Option<&str>,
    provider: &dyn GameProvider,
    transport: &dyn HttpTransport,
    now_ms: i64,
    on_progress: &mut impl FnMut(TrackerProgress) -> Result<()>,
) -> (PageTotals, Option<ChessBrowserError>) {
    let capabilities = provider.capabilities(spec);
    if let Err(error) = validate_filters(spec, &capabilities) {
        return (
            PageTotals {
                cursor: cursor.map(str::to_string),
                ..PageTotals::default()
            },
            Some(error),
        );
    }

    let mut totals = PageTotals {
        cursor: cursor.map(str::to_string),
        ..PageTotals::default()
    };
    let mut current_cursor = totals.cursor.clone();
    // Recency seed: a never-run association without an explicit `since`
    // tracks only games finished after this run starts. An explicit `--since`
    // takes the history path instead.
    if current_cursor.is_none() && spec.filters().since.is_none() {
        current_cursor = Some(provider.seed_cursor(now_ms));
        totals.cursor = current_cursor.clone();
    }

    let mut remaining: Option<u64> = spec.filters().max.map(u64::from);
    let mut page_index = 0u32;
    loop {
        if page_index >= MAX_PAGES_PER_RUN {
            return (
                totals,
                Some(ChessBrowserError::Tracker(
                    "run exceeded the page limit; the cursor may be stuck".into(),
                )),
            );
        }
        page_index += 1;

        let request_cap = match remaining {
            Some(0) => break,
            Some(left) => Some(left.min(u64::from(PAGE_SIZE)) as u32),
            None => Some(PAGE_SIZE),
        };
        let fetch = match provider.fetch(
            spec,
            current_cursor.as_deref(),
            request_cap,
            transport,
        ) {
            Ok(fetch) => fetch,
            Err(error) => return (totals, Some(error)),
        };

        let raw = fetch.games.len();
        if let Some(left) = remaining.as_mut() {
            *left = left.saturating_sub(raw as u64);
        }
        // Apply the filters the provider could not push down to its API. The
        // adapter advanced the cursor over the raw page, so dropping games
        // here never stalls the frontier.
        let games = apply_client_filters(fetch.games, spec, &capabilities.server_side);
        let next_cursor = fetch.next_cursor;
        let advanced = next_cursor.is_some();
        match db.ingest_external_games_with_progress(
            provider_id,
            tracker_id.0,
            &games,
            &IngestOptions::default(),
            |_| Ok(()),
        ) {
            Ok(report) => {
                totals.fetched += raw;
                totals.added += report.games_added;
                totals.restored += report.games_restored;
                totals.skipped += report.games_skipped;
                totals.pages += 1;
            }
            Err(error) => return (totals, Some(error)),
        }
        if let Some(next) = next_cursor {
            current_cursor = Some(next);
            totals.cursor = current_cursor.clone();
        }
        if let Err(error) = on_progress(TrackerProgress {
            pages_done: totals.pages,
            fetched_total: totals.fetched,
            added_total: totals.added,
        }) {
            return (totals, Some(error));
        }
        // Exhaustion: empty page, short page, or nowhere further to go.
        let page_size = request_cap.unwrap_or(u32::MAX);
        if raw == 0 || (raw as u64) < u64::from(page_size) || !advanced {
            break;
        }
    }
    (totals, None)
}

/// Applies the generic filters to already-fetched games, skipping any field
/// the provider reported as applied server-side. Color/opponent are relative
/// to the tracker's target player and matched case-insensitively.
fn apply_client_filters(
    games: Vec<ExternalGame>,
    spec: &TrackerSpec,
    server_side: &FilterSupport,
) -> Vec<ExternalGame> {
    let filters = spec.filters();
    let target = spec.player_username();
    games
        .into_iter()
        .filter(|game| {
            let meta = &game.meta;
            if !server_side.rated
                && let Some(rated) = filters.rated
                && meta.rated != Some(rated)
            {
                return false;
            }
            if !server_side.time_controls
                && !filters.time_controls.is_empty()
                && !meta
                    .time_control
                    .is_some_and(|time_control| filters.time_controls.contains(&time_control))
            {
                return false;
            }
            if !server_side.variants
                && !filters.variants.is_empty()
                && !meta
                    .variant
                    .is_some_and(|variant| filters.variants.contains(&variant))
            {
                return false;
            }
            if !server_side.since
                && let (Some(since), Some(created)) = (filters.since, meta.created_at_ms)
                && created < since
            {
                return false;
            }
            if !server_side.until
                && let (Some(until), Some(created)) = (filters.until, meta.created_at_ms)
                && created > until
            {
                return false;
            }
            if !server_side.color
                && let Some(color) = filters.color
                && target.and_then(|target| player_color(meta, target)) != Some(color)
            {
                return false;
            }
            if !server_side.opponent
                && let Some(opponent) = filters.opponent.as_deref()
                && !is_against(meta, target, opponent)
            {
                return false;
            }
            true
        })
        .collect()
}

fn player_color(meta: &GameMeta, target: &str) -> Option<Color> {
    if meta
        .white
        .as_deref()
        .is_some_and(|white| white.eq_ignore_ascii_case(target))
    {
        Some(Color::White)
    } else if meta
        .black
        .as_deref()
        .is_some_and(|black| black.eq_ignore_ascii_case(target))
    {
        Some(Color::Black)
    } else {
        None
    }
}

fn is_against(meta: &GameMeta, target: Option<&str>, opponent: &str) -> bool {
    let Some(target) = target else {
        return false;
    };
    let white = meta.white.as_deref();
    let black = meta.black.as_deref();
    let target_is_white = white.is_some_and(|value| value.eq_ignore_ascii_case(target));
    let target_is_black = black.is_some_and(|value| value.eq_ignore_ascii_case(target));
    if target_is_white {
        black.is_some_and(|value| value.eq_ignore_ascii_case(opponent))
    } else if target_is_black {
        white.is_some_and(|value| value.eq_ignore_ascii_case(opponent))
    } else {
        false
    }
}

/// Runs every stale tracker associated with `db`, opening each provider
/// through the registry. Intended for the "check trackers when a database is
/// opened" behavior; failures are returned per tracker rather than aborting
/// the batch. A tracker already fresh is reported as [`RunOutcome::Fresh`].
pub fn run_due_for_database(
    ctx: &RunContext<'_>,
    db: &mut Database,
    force: bool,
    mut on_progress: impl FnMut(TrackerProgress) -> Result<()>,
) -> Result<Vec<Result<TrackerRunReport>>> {
    let associations = ctx.store.associations_for_database(db.path())?;
    let mut reports = Vec::with_capacity(associations.len());
    for association in associations {
        let result = (|| {
            let tracker = ctx
                .store
                .get_tracker(association.tracker_id)?
                .ok_or_else(|| {
                    crate::ChessBrowserError::Tracker(format!(
                        "tracker {} not found",
                        association.tracker_id
                    ))
                })?;
            let provider = super::provider::provider_for(tracker.provider);
            run_tracker(
                ctx,
                association.tracker_id,
                db,
                force,
                provider,
                &mut on_progress,
            )
        })();
        reports.push(result);
    }
    Ok(reports)
}

/// Best-effort removal of a deleted tracker's "tracked by" rows from every
/// associated database. The global store deletes the tracker and its
/// associations; this clears the per-database `game_trackers` attribution,
/// which cannot cascade across files. Missing/unopenable databases are
/// skipped (the rows are only advisory).
pub fn purge_tracker_from_databases(
    store: &TrackerStore,
    tracker_id: TrackerId,
) -> Result<()> {
    for association in store.associations_for_tracker(tracker_id)? {
        if let Ok(db) = Database::open_writer(association.database_path.clone()) {
            let _ = db.forget_tracker_tracking(tracker_id.0);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracker::model::{GameFilters, Provider, TrackerSpec};
    use crate::tracker::provider::{
        FetchResult, FilterSupport, HttpResponse, ProviderCapabilities,
    };
    use crate::types::{ExternalGame, TimeControl, Variant};

    struct FakeProvider {
        games: Vec<ExternalGame>,
    }

    impl GameProvider for FakeProvider {
        fn provider(&self) -> Provider {
            Provider::Lichess
        }
        fn capabilities(&self, _spec: &TrackerSpec) -> ProviderCapabilities {
            ProviderCapabilities::default()
        }
        fn seed_cursor(&self, now_ms: i64) -> String {
            format!("{{\"since_ms\":{now_ms},\"last_id\":null}}")
        }
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            _cursor: Option<&str>,
            _page_cap: Option<u32>,
            _transport: &dyn HttpTransport,
        ) -> Result<FetchResult> {
            Ok(FetchResult {
                games: self.games.clone(),
                next_cursor: Some("{\"since_ms\":1,\"last_id\":\"g1\"}".into()),
            })
        }
    }

    struct NoTransport;
    impl HttpTransport for NoTransport {
        fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
            unreachable!("fake provider never uses the transport")
        }
    }

    fn game(id: &str) -> ExternalGame {
        ExternalGame {
            external_id: id.into(),
            pgn: "[Event \"T\"]\n[White \"A\"]\n[Black \"B\"]\n[Date \"2026.01.01\"]\n\
                  [Result \"1-0\"]\n\n1. e4 e5 1-0\n"
                .into(),
            meta: GameMeta::default(),
        }
    }

    /// A provider that claims no server-side filtering, so the engine must
    /// apply every filter client-side from `GameMeta`.
    struct ClientSideProvider {
        games: Vec<ExternalGame>,
    }

    impl GameProvider for ClientSideProvider {
        fn provider(&self) -> Provider {
            Provider::Lichess
        }
        fn capabilities(&self, _spec: &TrackerSpec) -> ProviderCapabilities {
            ProviderCapabilities {
                supports_incremental: true,
                server_side: FilterSupport::default(),
                time_controls: &[TimeControl::Blitz, TimeControl::Rapid],
                variants: &[Variant::Standard, Variant::Chess960],
                extra: &[],
                player_scoped: true,
                supports_rated: true,
            }
        }
        fn seed_cursor(&self, now_ms: i64) -> String {
            format!("{{\"since_ms\":{now_ms},\"last_id\":null}}")
        }
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            _cursor: Option<&str>,
            _page_cap: Option<u32>,
            _transport: &dyn HttpTransport,
        ) -> Result<FetchResult> {
            Ok(FetchResult {
                games: self.games.clone(),
                next_cursor: None,
            })
        }
    }

    /// A scripted provider: returns one page per call from `pages`, so tests
    /// can exercise multi-page runs and mid-run failures.
    struct ScriptedProvider {
        pages: std::cell::RefCell<Vec<Result<FetchResult>>>,
    }

    impl GameProvider for ScriptedProvider {
        fn provider(&self) -> Provider {
            Provider::Lichess
        }
        fn capabilities(&self, _spec: &TrackerSpec) -> ProviderCapabilities {
            ProviderCapabilities {
                supports_incremental: true,
                server_side: FilterSupport {
                    since: true,
                    until: true,
                    max: true,
                    time_controls: true,
                    variants: true,
                    rated: true,
                    color: true,
                    opponent: true,
                },
                time_controls: &[
                    TimeControl::UltraBullet,
                    TimeControl::Bullet,
                    TimeControl::Blitz,
                    TimeControl::Rapid,
                    TimeControl::Classical,
                    TimeControl::Correspondence,
                ],
                variants: &[
                    Variant::Standard,
                    Variant::Chess960,
                    Variant::Crazyhouse,
                    Variant::Antichess,
                    Variant::Atomic,
                    Variant::Horde,
                    Variant::KingOfTheHill,
                    Variant::RacingKings,
                    Variant::ThreeCheck,
                ],
                extra: &[],
                player_scoped: true,
                supports_rated: true,
            }
        }
        fn seed_cursor(&self, now_ms: i64) -> String {
            format!("{{\"since_ms\":{now_ms},\"last_id\":null}}")
        }
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            _cursor: Option<&str>,
            _page_cap: Option<u32>,
            _transport: &dyn HttpTransport,
        ) -> Result<FetchResult> {
            self.pages.borrow_mut().remove(0)
        }
    }

    fn scripted(pages: Vec<Result<FetchResult>>) -> ScriptedProvider {
        ScriptedProvider {
            pages: std::cell::RefCell::new(pages),
        }
    }

    fn page(ids: &[&str], next_cursor: Option<&str>) -> FetchResult {
        FetchResult {
            games: ids
                .iter()
                .map(|id| ExternalGame {
                    external_id: (*id).into(),
                    pgn: format!(
                        "[Event \"T\"]\n[White \"W{id}\"]\n[Black \"B{id}\"]\n\
                         [Date \"2026.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n"
                    ),
                    meta: GameMeta::default(),
                })
                .collect(),
            next_cursor: next_cursor.map(str::to_string),
        }
    }

    fn meta_game(
        id: &str,
        white: &str,
        black: &str,
        time_control: TimeControl,
        variant: Variant,
    ) -> ExternalGame {
        ExternalGame {
            external_id: id.into(),
            pgn: format!(
                "[Event \"T\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n\
                 [Date \"2026.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n"
            ),
            meta: GameMeta {
                time_control: Some(time_control),
                variant: Some(variant),
                rated: Some(true),
                white: Some(white.into()),
                black: Some(black.into()),
                created_at_ms: None,
            },
        }
    }

    #[test]
    fn client_side_filters_drop_games_the_provider_cannot_filter() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let filters = GameFilters {
            time_controls: vec![TimeControl::Blitz],
            variants: vec![Variant::Standard],
            ..GameFilters::default()
        };
        let spec = TrackerSpec::player_games("alice", filters);
        let tracker = store
            .create_tracker("t", Provider::Lichess, &spec, 3600, 0)
            .unwrap();
        let db_path = dir.path().join("db.cbdb");
        let mut db = Database::create(db_path.clone()).unwrap();
        store.associate(tracker.id, &db_path).unwrap();

        let provider = ClientSideProvider {
            games: vec![
                meta_game("keep", "alice", "b1", TimeControl::Blitz, Variant::Standard),
                meta_game("drop-tc", "c1", "c2", TimeControl::Rapid, Variant::Standard),
                meta_game("drop-variant", "d1", "d2", TimeControl::Blitz, Variant::Chess960),
            ],
        };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let report = run_tracker(
            &ctx,
            tracker.id,
            &mut db,
            false,
            &provider,
            |_| Ok(()),
        )
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran {
                fetched: 3,
                added: 1,
                ..
            }
        ));
        assert_eq!(db.game_count().unwrap(), 1);
    }

    #[test]
    fn run_fetches_advances_cursor_and_respects_staleness() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let tracker = store
            .create_tracker("t", Provider::Lichess, &spec, 3600, 0)
            .unwrap();
        let db_path = dir.path().join("db.cbdb");
        let mut db = Database::create(db_path.clone()).unwrap();
        store.associate(tracker.id, &db_path).unwrap();

        let provider = FakeProvider {
            games: vec![game("g1")],
        };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let report = run_tracker(
            &ctx,
            tracker.id,
            &mut db,
            false,
            &provider,
            |_| Ok(()),
        )
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran { added: 1, .. }
        ));
        assert_eq!(db.game_count().unwrap(), 1);

        let association = store.get_association(tracker.id, &db_path).unwrap().unwrap();
        assert!(association.cursor_json.is_some());
        assert_eq!(association.games_imported_total, 1);

        // Not stale yet (1 second of a 3600-second window): Fresh, no fetch.
        let empty = FakeProvider { games: vec![] };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1001,
        };
        let report = run_tracker(&ctx, tracker.id, &mut db, false, &empty, |_| Ok(()))
        .unwrap();
        assert_eq!(report.outcome, RunOutcome::Fresh);

        // Forced re-run: same content, so skipped rather than duplicated.
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1002,
        };
        let report = run_tracker(
            &ctx,
            tracker.id,
            &mut db,
            true,
            &provider,
            |_| Ok(()),
        )
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran {
                added: 0,
                skipped: 1,
                ..
            }
        ));
        assert_eq!(db.game_count().unwrap(), 1);
    }

    #[test]
    fn running_an_unassociated_tracker_errors() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let tracker = store
            .create_tracker("t", Provider::Lichess, &spec, 3600, 0)
            .unwrap();
        let db_path = dir.path().join("db.cbdb");
        let mut db = Database::create(db_path).unwrap();
        let provider = FakeProvider { games: vec![] };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        assert!(
            run_tracker(&ctx, tracker.id, &mut db, false, &provider, |_| Ok(()))
                .is_err()
        );
    }

    fn test_tracker(
        store: &TrackerStore,
        spec: &TrackerSpec,
        db_path: &std::path::Path,
    ) -> (TrackerId, Database) {
        let tracker = store
            .create_tracker("t", Provider::Lichess, spec, 3600, 0)
            .unwrap();
        let db = Database::create(db_path.to_path_buf()).unwrap();
        store.associate(tracker.id, db_path).unwrap();
        (tracker.id, db)
    }

    #[test]
    fn pages_to_exhaustion_import_every_page() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let db_path = dir.path().join("db.cbdb");
        let (id, mut db) = test_tracker(&store, &spec, &db_path);
        // Only a full page continues the loop; the short second page ends it.
        let full: Vec<String> = (0..1000).map(|n| format!("a{n}")).collect();
        let full_refs: Vec<&str> = full.iter().map(String::as_str).collect();
        let provider = scripted(vec![
            Ok(page(&full_refs, Some("{\"since_ms\":2}"))),
            Ok(page(&["b1"], Some("{\"since_ms\":3}"))),
        ]);
        let progress = std::cell::RefCell::new(Vec::new());
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let report = run_tracker(
            &ctx,
            id,
            &mut db,
            false,
            &provider,
            |event| {
                progress.borrow_mut().push(event);
                Ok(())
            },
        )
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran {
                fetched: 1001,
                added: 1001,
                pages: 2,
                ..
            }
        ));
        assert_eq!(db.game_count().unwrap(), 1001);
        assert_eq!(progress.borrow().len(), 2);
        let association = store.get_association(id, &db_path).unwrap().unwrap();
        assert_eq!(
            association.cursor_json.as_deref(),
            Some("{\"since_ms\":3}")
        );
    }

    #[test]
    fn run_budget_stops_after_max_games() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let filters = GameFilters {
            max: Some(2),
            ..GameFilters::default()
        };
        let spec = TrackerSpec::player_games("alice", filters);
        let db_path = dir.path().join("db.cbdb");
        let (id, mut db) = test_tracker(&store, &spec, &db_path);
        let provider = scripted(vec![
            Ok(page(&["a1", "a2"], Some("{\"since_ms\":2}"))),
            Ok(page(&["b1"], Some("{\"since_ms\":3}"))),
        ]);
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let report = run_tracker(&ctx, id, &mut db, false, &provider, |_| Ok(()))
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran {
                fetched: 2,
                added: 2,
                pages: 1,
                ..
            }
        ));
        assert_eq!(db.game_count().unwrap(), 2);
    }

    #[test]
    fn mid_run_failure_resumes_from_the_last_good_page() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let db_path = dir.path().join("db.cbdb");
        let (id, mut db) = test_tracker(&store, &spec, &db_path);
        // A full first page forces the loop to request a second page, which
        // fails. (Pages hold up to 1000 games; a short page would end the run
        // before the failure.)
        let first: Vec<String> = (0..1000).map(|n| format!("p{n}")).collect();
        let first_refs: Vec<&str> = first.iter().map(String::as_str).collect();
        let provider = scripted(vec![
            Ok(page(&first_refs, Some("{\"since_ms\":2}"))),
            Err(ChessBrowserError::Tracker("boom".into())),
        ]);
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let result = run_tracker(&ctx, id, &mut db, false, &provider, |_| Ok(()));
        assert!(result.is_err());
        assert_eq!(db.game_count().unwrap(), 1000);
        let association = store.get_association(id, &db_path).unwrap().unwrap();
        assert_eq!(
            association.cursor_json.as_deref(),
            Some("{\"since_ms\":2}")
        );
        assert!(
            association
                .last_error
                .as_deref()
                .is_some_and(|error| error.contains("boom"))
        );
    }

    /// Records the cursor it is called with and returns nothing, to assert
    /// recency-seeding behavior.
    struct CursorCapturingProvider {
        seen: std::cell::RefCell<Vec<Option<String>>>,
    }

    impl GameProvider for CursorCapturingProvider {
        fn provider(&self) -> Provider {
            Provider::Lichess
        }
        fn capabilities(&self, _spec: &TrackerSpec) -> ProviderCapabilities {
            ProviderCapabilities::default()
        }
        fn seed_cursor(&self, now_ms: i64) -> String {
            format!("{{\"since_ms\":{now_ms},\"last_id\":null}}")
        }
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            cursor: Option<&str>,
            _page_cap: Option<u32>,
            _transport: &dyn HttpTransport,
        ) -> Result<FetchResult> {
            self.seen.borrow_mut().push(cursor.map(str::to_string));
            Ok(FetchResult {
                games: vec![],
                next_cursor: None,
            })
        }
    }

    #[test]
    fn fresh_tracker_without_since_is_seeded_to_now() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let spec = TrackerSpec::player_games("alice", GameFilters::default());
        let db_path = dir.path().join("db.cbdb");
        let (id, mut db) = test_tracker(&store, &spec, &db_path);
        let provider = CursorCapturingProvider {
            seen: std::cell::RefCell::new(Vec::new()),
        };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        let report = run_tracker(&ctx, id, &mut db, false, &provider, |_| Ok(()))
        .unwrap();
        assert!(matches!(
            report.outcome,
            RunOutcome::Ran { fetched: 0, .. }
        ));
        let seen = provider.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0]
                .as_deref()
                .is_some_and(|cursor| cursor.contains("\"since_ms\":1000000")),
            "expected a seed at now_ms, got {:?}",
            seen[0]
        );
    }

    #[test]
    fn explicit_since_skips_the_seed() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        let filters = GameFilters {
            since: Some(5_000),
            ..GameFilters::default()
        };
        let spec = TrackerSpec::player_games("alice", filters);
        let db_path = dir.path().join("db.cbdb");
        let (id, mut db) = test_tracker(&store, &spec, &db_path);
        let provider = CursorCapturingProvider {
            seen: std::cell::RefCell::new(Vec::new()),
        };
        let ctx = RunContext {
            store: &store,
            transport: &NoTransport,
            now: 1000,
        };
        run_tracker(&ctx, id, &mut db, false, &provider, |_| Ok(()))
        .unwrap();
        assert_eq!(*provider.seen.borrow(), vec![None]);
    }
}
