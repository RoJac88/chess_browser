//! Tracker engine: run a tracker against one associated database.
//!
//! Staleness and the cursor live on the association, so the same tracker can
//! feed several databases independently. The engine fetches through the
//! provider adapter, imports through the CBDB external-game path (reusing the
//! normal content dedup) and only advances the cursor on success.

use crate::types::{Color, ExternalGame, GameMeta};
use crate::{Database, IngestOptions, Result};

use super::model::{RunOutcome, TrackerId, TrackerRunReport, TrackerSpec};
use super::provider::{FilterSupport, GameProvider, HttpTransport, validate_filters};
use super::store::TrackerStore;

/// Runs one tracker against one database association. Returns
/// [`RunOutcome::Fresh`] without fetching when the association is not stale
/// and `force` is false.
pub fn run_tracker(
    store: &TrackerStore,
    tracker_id: TrackerId,
    db: &mut Database,
    force: bool,
    provider: &dyn GameProvider,
    transport: &dyn HttpTransport,
    now: i64,
) -> Result<TrackerRunReport> {
    let tracker = store.get_tracker(tracker_id)?.ok_or_else(|| {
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
    let association = store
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

    let result = run_once(
        db,
        &tracker.spec,
        tracker.provider.as_str(),
        tracker_id,
        association.cursor(),
        provider,
        transport,
    );

    match result {
        Ok((fetched, report, next_cursor)) => {
            store.record_run_success(
                tracker_id,
                &database_path,
                next_cursor.as_deref(),
                report.games_added,
                now,
            )?;
            Ok(TrackerRunReport {
                tracker_id,
                tracker_name: tracker.name,
                database_path,
                outcome: RunOutcome::Ran {
                    fetched,
                    added: report.games_added,
                    restored: report.games_restored,
                    skipped: report.games_skipped,
                },
            })
        }
        Err(error) => {
            let _ = store.record_run_error(
                tracker_id,
                &database_path,
                &error.to_string(),
                now,
            );
            Err(error)
        }
    }
}

type RunOnce = (
    usize,
    crate::types::IngestReport,
    Option<String>,
);

fn run_once(
    db: &mut Database,
    spec: &TrackerSpec,
    provider_id: &str,
    tracker_id: TrackerId,
    cursor: Option<&str>,
    provider: &dyn GameProvider,
    transport: &dyn HttpTransport,
) -> Result<RunOnce> {
    let capabilities = provider.capabilities(spec);
    validate_filters(spec, &capabilities)?;
    let fetch = provider.fetch(spec, cursor, transport)?;
    let fetched = fetch.games.len();
    // Apply the filters the provider could not push down to its API. The
    // adapter already advanced the cursor over the raw fetch, so dropping
    // games here never stalls the frontier.
    let games = apply_client_filters(fetch.games, spec, &capabilities.server_side);
    let report = db.ingest_external_games_with_progress(
        provider_id,
        tracker_id.0,
        &games,
        &IngestOptions::default(),
        |_| Ok(()),
    )?;
    Ok((fetched, report, fetch.next_cursor))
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
    store: &TrackerStore,
    db: &mut Database,
    force: bool,
    transport: &dyn HttpTransport,
    now: i64,
) -> Result<Vec<Result<TrackerRunReport>>> {
    let associations = store.associations_for_database(db.path())?;
    let mut reports = Vec::with_capacity(associations.len());
    for association in associations {
        let result = (|| {
            let tracker = store.get_tracker(association.tracker_id)?.ok_or_else(|| {
                crate::ChessBrowserError::Tracker(format!(
                    "tracker {} not found",
                    association.tracker_id
                ))
            })?;
            let provider = super::provider::provider_for(tracker.provider);
            run_tracker(store, association.tracker_id, db, force, provider, transport, now)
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
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            _cursor: Option<&str>,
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
            }
        }
        fn fetch(
            &self,
            _spec: &TrackerSpec,
            _cursor: Option<&str>,
            _transport: &dyn HttpTransport,
        ) -> Result<FetchResult> {
            Ok(FetchResult {
                games: self.games.clone(),
                next_cursor: None,
            })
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
        let report = run_tracker(
            &store,
            tracker.id,
            &mut db,
            false,
            &provider,
            &NoTransport,
            1000,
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
        let report = run_tracker(
            &store,
            tracker.id,
            &mut db,
            false,
            &provider,
            &NoTransport,
            1000,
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
        let report = run_tracker(
            &store,
            tracker.id,
            &mut db,
            false,
            &empty,
            &NoTransport,
            1001,
        )
        .unwrap();
        assert_eq!(report.outcome, RunOutcome::Fresh);

        // Forced re-run: same content, so skipped rather than duplicated.
        let report = run_tracker(
            &store,
            tracker.id,
            &mut db,
            true,
            &provider,
            &NoTransport,
            1002,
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
        assert!(
            run_tracker(
                &store,
                tracker.id,
                &mut db,
                false,
                &provider,
                &NoTransport,
                1000,
            )
            .is_err()
        );
    }
}
