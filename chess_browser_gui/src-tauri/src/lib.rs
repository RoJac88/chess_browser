use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use tauri_specta::Event;
use chess_browser_core::CbdbGameId;
use tauri::Manager;

use crate::engine::EngineTasks;
use crate::tasks::TaskManager;

mod board_state;
mod book;
mod chessbase;
mod chessbase_sessions;
mod clipboard;
mod session_cache;
mod config;
mod dto;
mod analysis;
mod engine;
mod entity_cache;
mod error;
mod events;
mod ext_drop;
mod filesystem;
mod game_crud;
mod game_viewer;
mod games;
mod import;
mod lru_cache;
mod maintenance;
mod paste;
mod pgn;
mod pgn_session;
mod tasks;
mod tracker;
mod tracker_dto;
mod updates;

/// Single-slot cache for expensive position-candidate scans, so paging a
/// large filtered selection does not rescan index matches on every page.
/// Invalidated when any mutating command bumps [`AppState::generation`] or
/// when the filter fingerprint changes.
pub struct CandidateCacheEntry {
    pub key: String,
    pub generation: u64,
    pub candidates: Arc<Vec<CbdbGameId>>,
}

pub struct AppState {
    pub board_states: Mutex<HashMap<String, board_state::BoardStateEntry>>,
    pub pgn_clipboard: Mutex<Option<clipboard::PgnClipboardSlot>>,
    pub engine_tasks: EngineTasks,
    /// Engine processes of running analysis tasks, keyed by task id, so app
    /// exit can kill them (their tasks never get to shut them down).
    pub analysis_engines: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<tokio::process::Child>>>>,
    /// Bounds how many game-page queries may hit SQLite concurrently.
    pub page_permits: Arc<tokio::sync::Semaphore>,
    /// Active index-rebuild cancel flags keyed by database path (lazy
    /// rebuilds triggered by queries; explicit operations use task-scoped
    /// flags in [`TaskManager`]).
    pub rebuild_cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Active opening-book query cancel flags keyed by database path. Each
    /// new `book_moves` call swaps in a fresh flag and cancels the previous
    /// one, so fast scrolling supersedes stale scans without a separate
    /// cancel command. `Arc` so workers can reap entries after `.await`.
    pub book_cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// Bumped by every mutating command; used for candidate-cache invalidation.
    pub generation: AtomicU64,
    pub candidate_cache: Mutex<Option<CandidateCacheEntry>>,
    /// Memoized player/event lists keyed by database path (see
    /// [`entity_cache`]); cleared by [`AppState::bump_generation`] so any
    /// mutation forces a fresh aggregation.
    pub entity_cache: entity_cache::EntityCache,
    /// Pool of open PGN databases keyed by file path (see [`pgn_session`]),
    /// so repeated PGN commands skip the whole-file re-read and re-parse.
    pub pgn_sessions: pgn_session::PgnSessionCache,
    /// Pool of open Classic CBH databases keyed by file path — mirrors
    /// `pgn_sessions` so 4.4M Mega Database does not re-read 205MB CBH per page.
    pub chessbase_sessions: chessbase_sessions::ChessbaseSessionCache,
    /// Registry of long-running background operations.
    pub tasks: TaskManager,
    /// Set once the user confirms quitting despite active tasks.
    pub force_exit: AtomicBool,
    pub updates: updates::UpdateManager,
}

impl AppState {
    pub fn bump_generation(&self) {
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut cache) = self.candidate_cache.lock() {
            *cache = None;
        }
        self.entity_cache.clear();
    }
}

/// Builds the tauri-specta command registry: the single source of truth for
/// both the runtime invoke handler and the generated TypeScript bindings
/// (`chess_browser_gui/src/bindings.ts`, via [`export_bindings`]).
/// Every `#[tauri::command]` must be listed here; the generated file carries
/// the verbatim command names, argument types and `Result` error shapes, so
/// the frontend never reconstructs names (see the former `commandName`
/// regex in `commands.ts`).
fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::new().commands(tauri_specta::collect_commands![
        filesystem::list_directory,
        filesystem::entry_info,
        filesystem::get_default_directory,
        filesystem::open_database,
        filesystem::create_database,
        filesystem::create_pgn_database,
        filesystem::create_folder,
        filesystem::rename_entry,
        filesystem::trash_entries,
        filesystem::delete_entries,
        filesystem::move_entries,
        games::query_games,
        games::query_game_ids,
        games::selection_stats,
        games::set_games_deleted,
        games::cancel_index_rebuild,
        games::openings_ready,
        games::list_players,
        games::list_events,
        games::load_crosstable,
        games::db_cache_info,
        games::clear_db_cache,
        tasks::list_tasks,
        tasks::create_import_task,
        tasks::create_game_transfer_task,
        tasks::create_maintenance_task,
        tasks::create_tracker_run_task,
        tasks::start_task,
        tasks::cancel_task,
        tasks::remove_task,
        tasks::clear_finished_tasks,
        tasks::request_exit,
        book::book_index_status,
        book::book_moves,
        game_viewer::load_game,
        game_viewer::save_game,
        game_viewer::new_game_view,
        chessbase::cbh_query_games,
        chessbase::cbh_load_game,
        chessbase::cbh_list_players,
        chessbase::cbh_list_events,
        paste::copy_game_pgn,
        paste::apply_paste_game,
        paste::copy_games_pgn,
        paste::paste_from_clipboard,
        paste::paste_games_app_clipboard,
        paste::paste_games_both,
        paste::paste_games,
        paste::inspect_game_transfer,
        game_crud::create_game,
        game_crud::delete_game,
        pgn::pgn_query_games,
        pgn::pgn_parse_errors,
        pgn::pgn_matching_ids,
        pgn::pgn_load_game,
        pgn::pgn_save_game,
        pgn::pgn_create_game,
        pgn::pgn_delete_game,
        pgn::pgn_delete_games,
        clipboard::clipboard_list,
        clipboard::ensure_app_clipboard,
        clipboard::clipboard_system_list,
        clipboard::get_app_clipboard_path,
        clipboard::clipboard_load_game,
        clipboard::clipboard_save_game,
        clipboard::clipboard_create_game,
        clipboard::clipboard_delete_games,
        clipboard::clipboard_move,
        clipboard::clipboard_copy_game,
        paste::append_games_to_app_clipboard,
        paste::clear_app_clipboard,
        game_viewer::validate_move,
        game_viewer::reply_moves,
        game_viewer::position_info,
        board_state::set_board_state,
        board_state::remove_board_state,
        board_state::list_board_states,
        config::get_config_startup,
        config::get_config_directory,
        config::resolve_config_asset,
        config::get_style_catalog,
        config::save_config,
        config::save_keybindings,
        config::get_default_keybindings,
        filesystem::resolve_favorites,
        filesystem::resolve_pinned_folders,
        filesystem::get_file_properties,
        filesystem::get_db_deep_properties,
        engine::engine_handshake,
        engine::autodetect_stockfish,
        engine::engine_start,
        engine::engine_pause,
        engine::engine_set_position,
        engine::engine_continue,
        engine::engine_stop,
        analysis::create_game_analysis_task,
        analysis::apply_game_analysis_to_buffer,
        tracker::list_trackers,
        tracker::list_database_trackers,
        tracker::create_tracker,
        tracker::update_tracker,
        tracker::delete_tracker,
        tracker::associate_tracker,
        tracker::disassociate_tracker,
        tracker::get_tracker_capabilities,
        tracker::list_broadcasts,
        tracker::list_top_broadcasts,
        updates::check_for_update,
        updates::install_update,
        updates::cancel_update_download,
        updates::set_unsaved_changes,
    ])
    .events(tauri_specta::collect_events![
        events::TaskUpdated,
        events::TaskRemoved,
        events::GamesChanged,
        events::ClipboardChanged,
        events::ConfigChanged,
        events::BoardStatesChanged,
        events::AppCloseRequested,
        events::DbCacheCleared,
        events::IndexRebuildProgress,
        events::IndexRebuildFinished,
        events::DatabasesChanged,
        events::OpenSettings,
        events::DatabaseOpenFailed,
        events::UpdateProgress,
        analysis::GameAnalysisReady,
    ])
}

/// Stops every engine process before the app goes away.
fn kill_engine_processes(state: &AppState) {
    engine::kill_all_engines(&state.engine_tasks);
    for (_, child) in state.analysis_engines.lock().unwrap().drain() {
        if let Ok(mut child) = child.try_lock() {
            let _ = child.start_kill();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(ext_drop::init())
        .invoke_handler(builder.invoke_handler())
        // Required before any typed emit/listen: mounts the event-name
        // registry the generated `events.*` helpers resolve against.
        .setup(move |app| {
            builder.mount_events(app);
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::Destroyed => {
                    let label = window.label();
                    if label.starts_with("game-") {
                        let app = window.app_handle();
                        app.state::<AppState>()
                            .board_states
                            .lock()
                            .unwrap()
                            .remove(label);
                        engine::kill_engine(&app.state::<AppState>().engine_tasks, label);
                        app.state::<AppState>().updates.window_destroyed(label);
                        // Nobody is left to receive a window analysis.
                        for task in app.state::<AppState>().tasks.cancel_window_analyses(label) {
                            let _ = events::TaskUpdated(task).emit(app);
                        }
                        let _ = events::BoardStatesChanged(()).emit(app);
                    }
                }
                // Block closing the main window while background tasks are
                // running; the frontend confirms and calls `request_exit`.
                tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                    let state = window.state::<AppState>();
                    if !state.force_exit.load(std::sync::atomic::Ordering::Relaxed)
                        && state.tasks.has_active()
                    {
                        api.prevent_close();
                        let _ = events::AppCloseRequested(()).emit(window);
                    }
                }
                _ => {}
            }
        })
        .manage(AppState {
            board_states: Mutex::new(HashMap::new()),
            pgn_clipboard: Mutex::new(None),
            engine_tasks: Arc::new(Mutex::new(HashMap::new())),
            analysis_engines: Mutex::new(HashMap::new()),
            page_permits: Arc::new(tokio::sync::Semaphore::new(8)),
            rebuild_cancels: Mutex::new(HashMap::new()),
            book_cancels: Arc::new(Mutex::new(HashMap::new())),
            generation: AtomicU64::new(0),
            candidate_cache: Mutex::new(None),
            entity_cache: entity_cache::EntityCache::new(),
            pgn_sessions: pgn_session::PgnSessionCache::new(4),
            chessbase_sessions: chessbase_sessions::ChessbaseSessionCache::new(4),
            tasks: TaskManager::new(),
            force_exit: AtomicBool::new(false),
            updates: updates::UpdateManager::default(),
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            kill_engine_processes(&app_handle.state::<AppState>());
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::dto::*;

    /// Regenerates the typed frontend bindings from the command registry.
    /// Run via `cargo test -p chess_browser_gui export_bindings` (working
    /// directory is the crate root, so the path lands in
    /// `chess_browser_gui/src/bindings.ts`). The file is committed so the
    /// frontend builds without running Rust; CI can enforce freshness by
    /// re-running this test and checking `git diff --exit-code`.
    #[test]
    fn export_bindings() {
        super::specta_builder()
            .export(
                specta_typescript::Typescript::default(),
                "../src/bindings.ts",
            )
            .expect("failed to export TypeScript bindings");
    }

    /// Fails whenever the committed `bindings.ts` no longer matches the
    /// command/event registry, so any `cargo test --workspace` run (CI or
    /// local) rejects stale bindings instead of shipping drifted types.
    /// Regenerate with `cargo test -p chess_browser_gui export_bindings`
    /// and commit the file together with the Rust change that moved it.
    #[test]
    fn bindings_are_fresh() {
        // The RC has no render-to-string API, so render to a temp file and
        // diff it against the committed one.
        let path = std::env::temp_dir().join(format!(
            "chess_browser_bindings_fresh_{}.ts",
            std::process::id()
        ));
        super::specta_builder()
            .export(specta_typescript::Typescript::default(), &path)
            .expect("failed to render TypeScript bindings");
        let fresh = std::fs::read_to_string(&path).expect("temp export exists");
        let _ = std::fs::remove_file(&path);
        let on_disk = std::fs::read_to_string("../src/bindings.ts")
            .expect("bindings.ts must exist (it is committed)");
        assert!(
            fresh == on_disk || fresh.trim_end() == on_disk.trim_end(),
            "bindings.ts is stale — run `cargo test -p chess_browser_gui export_bindings` \
             and commit the regenerated file with your Rust change"
        );
    }

    #[test]
    fn book_status_dto_state_serializes_kebab_case() {
        let cases = [
            (BookIndexStateDto::Ready, "ready"),
            (BookIndexStateDto::Stale, "stale"),
            (BookIndexStateDto::Dirty, "dirty"),
            (BookIndexStateDto::Missing, "missing"),
        ];
        for (state, expected) in cases {
            assert_eq!(
                serde_json::to_value(state).unwrap(),
                serde_json::json!(expected)
            );
        }
    }

    #[test]
    fn book_dtos_serialize_camel_case() {
        let status = BookIndexStatusDto {
            state: BookIndexStateDto::Stale,
            pending: 3,
            exact_segments: 12,
            game_count: 250_000,
            book_start_ready: true,
        };
        let json = serde_json::to_value(status).unwrap();
        assert_eq!(json["state"], "stale");
        assert_eq!(json["pending"], 3);
        assert_eq!(json["exactSegments"], 12);
        assert_eq!(json["gameCount"], 250_000);
        assert_eq!(json["bookStartReady"], true);

        let stats = BookPositionStatsDto {
            total_games: 4,
            white_wins: 2,
            draws: 1,
            black_wins: 1,
            unknown: 0,
            avg_rating: Some(2217),
            performance: Some(2300),
            moves: vec![BookMoveStatsDto {
                uci: "e2e4".into(),
                san: "e4".into(),
                games: 2,
                white_wins: 1,
                draws: 0,
                black_wins: 1,
                unknown: 0,
                avg_rating: Some(2125),
                performance: Some(2125),
            }],
        };
        let json = serde_json::to_value(stats).unwrap();
        assert_eq!(json["totalGames"], 4);
        assert_eq!(json["avgRating"], 2217);
        assert_eq!(json["moves"][0]["whiteWins"], 1);
        assert_eq!(json["moves"][0]["san"], "e4");
        assert_eq!(json["moves"][0]["performance"], 2125);
    }

    #[test]
    fn task_dto_serde_shape() {
        let dto = TaskDto {
            id: 7,
            kind: "import-pgn".into(),
            title: "Import PGN files".into(),
            target_path: Some("/db/A.cbdb".into()),
            target_name: "A".into(),
            status: TaskStatusDto::Running,
            cancellable: true,
            created_at: 1_000,
            started_at: Some(1_100),
            ended_at: None,
            auto_confirm_deadline: None,
            payload: Some(TaskPayloadDto::ImportPgn {
                files: vec!["a.pgn".into()],
            }),
            progress: Some(TaskProgressDto {
                current: 2,
                total: Some(10),
                message: "Parsing · a.pgn (1/1)".into(),
            }),
            result: None,
            error: None,
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["id"], 7);
        assert_eq!(json["kind"], "import-pgn");
        assert_eq!(json["targetPath"], "/db/A.cbdb");
        assert_eq!(json["status"], "running");
        assert_eq!(json["cancellable"], true);
        assert_eq!(json["payload"]["type"], "importPgn");
        assert_eq!(json["payload"]["files"][0], "a.pgn");
        assert_eq!(json["progress"]["total"], 10);
        assert_eq!(json["progress"]["message"], "Parsing · a.pgn (1/1)");
        assert!(json["result"].is_null());
        assert!(json["endedAt"].is_null());
    }

    #[test]
    fn task_status_and_transfer_payload_serialize_kebab_camel() {
        let cases = [
            (TaskStatusDto::AwaitingConfirmation, "awaiting-confirmation"),
            (TaskStatusDto::Queued, "queued"),
            (TaskStatusDto::Cancelling, "cancelling"),
            (TaskStatusDto::Completed, "completed"),
            (TaskStatusDto::Failed, "failed"),
            (TaskStatusDto::Cancelled, "cancelled"),
        ];
        for (status, expected) in cases {
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::json!(expected)
            );
        }

        let transfer = TaskPayloadDto::GameTransfer {
            sources: vec![TaskTransferSourceDto {
                name: "System clipboard".into(),
                count: 5,
            }],
            destination_name: "App clipboard".into(),
            destination_kind: "clipboard".into(),
        };
        let json = serde_json::to_value(&transfer).unwrap();
        assert_eq!(json["type"], "gameTransfer");
        assert_eq!(json["sources"][0]["name"], "System clipboard");
        assert_eq!(json["destinationKind"], "clipboard");

        assert!(!TaskStatusDto::Running.is_terminal());
        assert!(TaskStatusDto::Completed.is_terminal());
        assert!(TaskStatusDto::Failed.is_terminal());
        assert!(TaskStatusDto::Cancelled.is_terminal());
    }

    #[test]
    fn filter_dto_accepts_partial_filters() {
        let by_event: FilterDto =
            serde_json::from_str(r#"{"event":"Alpha"}"#).expect("partial event filter");
        assert!(!by_event.ignore_colors);
        assert_eq!(by_event.event.as_deref(), Some("Alpha"));
        assert!(by_event.player.is_none());

        let by_player: FilterDto =
            serde_json::from_str(r#"{"player":"Alice"}"#).expect("partial player filter");
        assert!(!by_player.ignore_colors);
        assert_eq!(by_player.player.as_deref(), Some("Alice"));

        let with_flag: FilterDto =
            serde_json::from_str(r#"{"player":"Alice","ignoreColors":true}"#).unwrap();
        assert!(with_flag.ignore_colors);
    }

    #[test]
    fn paste_outcome_dto_serde_shape() {
        let conflict = PasteOutcomeDto::Conflict {
            ply: 1,
            buffer_san: "e5".into(),
            pasted_san: "c5".into(),
            can_insert_variation: true,
        };
        let json = serde_json::to_value(conflict).unwrap();
        assert_eq!(json["kind"], "conflict");
        assert_eq!(json["ply"], 1);
        assert_eq!(json["buffer_san"], "e5");
        assert_eq!(json["pasted_san"], "c5");
        assert_eq!(json["can_insert_variation"], true);
    }

    #[test]
    fn ingest_report_dto_serde_shape() {
        let dto = IngestReportDto {
            file: "Clipboard".into(),
            games_added: 3,
            games_restored: 1,
            games_skipped: 2,
            errors: vec![(2, "bad move".into())],
            error: None,
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["file"], "Clipboard");
        assert_eq!(json["gamesAdded"], 3);
        assert_eq!(json["gamesRestored"], 1);
        assert_eq!(json["gamesSkipped"], 2);
        assert_eq!(json["errors"][0][0], 2);
        assert_eq!(json["errors"][0][1], "bad move");
    }

    #[test]
    fn save_game_tags_dto_accepts_frontend_snake_case_keys() {
        // The frontend passes the viewer's GameTagsView object through
        // verbatim with snake_case keys; these must not be dropped by serde.
        let req: SaveGameRequest = serde_json::from_str(
            r#"{
                "gameId": 7,
                "initialFen": "",
                "initialComment": null,
                "initialTags": [],
                "annotations": [],
                "tags": {
                    "white": "Carlsen",
                    "black": "Caruana",
                    "white_elo": 2850,
                    "black_elo": null,
                    "event": "WCh",
                    "site": "London",
                    "date": "2026.01.01",
                    "round": "1",
                    "result": "1-0",
                    "custom_tags": [["TimeControl", "300+2"], ["Annotator", "Kasparov"]]
                }
            }"#,
        )
        .expect("frontend-shaped save request");
        assert_eq!(req.game_id, 7);
        assert_eq!(req.tags.white_elo, Some(2850));
        assert_eq!(
            req.tags.custom_tags,
            vec![
                ("TimeControl".to_string(), "300+2".to_string()),
                ("Annotator".to_string(), "Kasparov".to_string()),
            ]
        );
        let tags = req.tags.into_tags();
        assert_eq!(tags.white.as_deref(), Some("Carlsen"));
        assert_eq!(tags.white_elo, Some(2850));
    }

    #[test]
    fn copy_game_request_preserves_custom_tags() {
        let req: CopyGameRequest = serde_json::from_str(
            r#"{
                "initialFen": "start",
                "initialComment": null,
                "initialTags": [],
                "annotations": [],
                "tags": {
                    "white": "A",
                    "black": "B",
                    "white_elo": null,
                    "black_elo": null,
                    "event": null,
                    "site": null,
                    "date": "????.??.??",
                    "round": null,
                    "result": "*",
                    "custom_tags": [["PuzzleId", "4711"]]
                }
            }"#,
        )
        .expect("frontend-shaped copy request");
        assert_eq!(
            req.tags.custom_tags,
            vec![("PuzzleId".to_string(), "4711".to_string())]
        );
    }

    #[test]
    fn copy_games_pgn_dto_serde_shape() {
        let dto = CopyGamesPgnDto {
            bytes: 4096,
            count: 190,
            destination: "system".into(),
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["bytes"], 4096);
        assert_eq!(json["count"], 190);
        assert_eq!(json["destination"], "system");
    }

    #[test]
    fn paste_resolve_dto_serde_shape() {
        let empty = PasteResolveDto {
            status: "empty".into(),
            report: None,
            sources: None,
        };
        let json = serde_json::to_value(empty).unwrap();
        assert_eq!(json["status"], "empty");
        assert!(json["report"].is_null());
        assert!(json["sources"].is_null());

        let conflict = PasteResolveDto {
            status: "conflict".into(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto { count: 190 },
                app: PasteSourceDto { count: 5 },
            }),
        };
        let json = serde_json::to_value(conflict).unwrap();
        assert_eq!(json["status"], "conflict");
        assert_eq!(json["sources"]["system"]["count"], 190);
        assert_eq!(json["sources"]["app"]["count"], 5);
    }

    #[test]
    fn engine_handshake_dto_serde_shape() {
        let dto = EngineHandshakeDto {
            name: "Stockfish 18".into(),
            author: Some("the Stockfish developers".into()),
            options: vec![
                UciOptionDto {
                    name: "Threads".into(),
                    option_type: "spin".into(),
                    default: Some(serde_json::json!(1)),
                    min: Some(1),
                    max: Some(1024),
                    vars: None,
                },
                UciOptionDto {
                    name: "Ponder".into(),
                    option_type: "check".into(),
                    default: Some(serde_json::json!(false)),
                    min: None,
                    max: None,
                    vars: None,
                },
                UciOptionDto {
                    name: "Style".into(),
                    option_type: "combo".into(),
                    default: Some(serde_json::json!("Solid")),
                    min: None,
                    max: None,
                    vars: Some(vec!["Solid".into(), "Risky".into()]),
                },
            ],
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["name"], "Stockfish 18");
        assert_eq!(json["options"][0]["type"], "spin");
        assert_eq!(json["options"][0]["min"], 1);
        assert_eq!(json["options"][0]["max"], 1024);
        assert_eq!(json["options"][1]["type"], "check");
        assert_eq!(json["options"][1]["default"], false);
        assert_eq!(json["options"][2]["type"], "combo");
        assert_eq!(json["options"][2]["vars"][1], "Risky");
        assert!(json["options"][2]["min"].is_null());
    }

    #[test]
    fn game_selector_dto_accepts_frontend_wire_format() {
        let ids: GameSelectorDto =
            serde_json::from_str(r#"{"kind":"ids","ids":[3,1,2]}"#).expect("ids selector");
        match &ids {
            GameSelectorDto::Ids { ids } => assert_eq!(ids, &[3, 1, 2]),
            _ => panic!("expected ids variant"),
        }

        let bare: GameSelectorDto = serde_json::from_str(r#"{"kind":"allMatching"}"#)
            .expect("all-matching selector without filter");
        match &bare {
            GameSelectorDto::AllMatching {
                filter,
                exclude_ids,
            } => {
                assert!(filter.is_none());
                assert!(exclude_ids.is_empty());
            }
            _ => panic!("expected allMatching variant"),
        }

        let excluded: GameSelectorDto = serde_json::from_str(
            r#"{"kind":"allMatching","filter":{"event":"Zürich"},"excludeIds":[7,9]}"#,
        )
        .expect("all-matching selector with filter and exclusions");
        match &excluded {
            GameSelectorDto::AllMatching {
                filter,
                exclude_ids,
            } => {
                assert_eq!(
                    filter.as_ref().and_then(|f| f.event.clone()).as_deref(),
                    Some("Zürich")
                );
                assert_eq!(exclude_ids, &[7, 9]);
            }
            _ => panic!("expected allMatching variant"),
        }

        let unknown: Result<GameSelectorDto, _> = serde_json::from_str(r#"{"kind":"everything"}"#);
        assert!(unknown.is_err(), "unknown kinds must be rejected");
    }

    #[test]
    fn selection_stats_and_game_ids_page_serde_shape() {
        let stats = SelectionStatsDto {
            total: 250_000,
            deletable: 249_000,
            restorable: 1_000,
        };
        let json = serde_json::to_value(stats).unwrap();
        assert_eq!(json["total"], 250_000);
        assert_eq!(json["deletable"], 249_000);
        assert_eq!(json["restorable"], 1_000);

        let page = GameIdsPageDto {
            total: 12,
            offset: 4,
            ids: vec![5, 6],
        };
        let json = serde_json::to_value(page).unwrap();
        assert_eq!(json["total"], 12);
        assert_eq!(json["offset"], 4);
        assert_eq!(json["ids"], serde_json::json!([5, 6]));
    }

    #[test]
    fn db_cache_info_dto_serializes_camel_case() {
        let dto = crate::entity_cache::EntityCacheInfo {
            players_cached: true,
            events_cached: false,
            player_entries: 3,
            event_entries: 0,
            estimated_bytes: 4096,
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["playersCached"], true);
        assert_eq!(json["eventsCached"], false);
        assert_eq!(json["playerEntries"], 3);
        assert_eq!(json["eventEntries"], 0);
        assert_eq!(json["estimatedBytes"], 4096);
    }
}
