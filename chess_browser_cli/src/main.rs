mod cli;
mod commands;
mod output;
mod progress;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Cli, Command};

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::Import {
            db_path,
            pgn_file,
            compression_level,
            defer_indexes,
        } => commands::games::run_import(&db_path, pgn_file, compression_level, defer_indexes),
        Command::List { db_path } => commands::games::run_list(&db_path),
        Command::Show { db_path, id } => commands::games::run_show(&db_path, id),
        Command::QueryPosition { db_path, fen } => {
            commands::search::run_query_position(&db_path, fen)
        }
        Command::Book {
            db_path,
            fen,
            limit,
        } => commands::search::run_book(&db_path, fen, limit),
        Command::QueryMask {
            db_path,
            constraints,
        } => commands::search::run_query_mask(&db_path, constraints),
        Command::Migrate { db_path, dry_run } => {
            commands::maintenance::run_migrate(&db_path, dry_run)
        }
        Command::Status { db_path, json } => commands::maintenance::run_status(&db_path, json),
        Command::Verify {
            db_path,
            deep,
            json,
        } => commands::maintenance::run_verify(&db_path, deep, json),
        Command::Purge { db_path, yes } => commands::indexes::run_purge(&db_path, yes),
        Command::Compact { db_path } => commands::indexes::run_compact(&db_path),
        Command::Vacuum { db_path } => commands::indexes::run_vacuum(&db_path),
        Command::Reindex {
            db_path,
            index,
            force,
        } => commands::indexes::run_reindex(&db_path, index, force),
        Command::SetCompressionLevel { db_path, level } => {
            commands::indexes::run_set_compression_level(&db_path, level)
        }
        Command::Tracker { command } => match command {
            crate::cli::TrackerCommand::Create {
                name,
                provider,
                player,
                broadcast,
                filters,
                stale_after,
            } => commands::trackers::run_create(
                &name,
                provider,
                player.as_deref(),
                broadcast.as_deref(),
                &filters,
                &stale_after,
            ),
            crate::cli::TrackerCommand::List { db } => {
                commands::trackers::run_list(db.as_deref())
            }
            crate::cli::TrackerCommand::Show { id } => commands::trackers::run_show(id),
            crate::cli::TrackerCommand::Update {
                id,
                name,
                player,
                broadcast,
                filters,
                stale_after,
            } => commands::trackers::run_update(
                id,
                name.as_deref(),
                player.as_deref(),
                broadcast.as_deref(),
                &filters,
                stale_after.as_deref(),
            ),
            crate::cli::TrackerCommand::Delete { id } => {
                commands::trackers::run_delete(id)
            }
            crate::cli::TrackerCommand::Associate { id, db } => {
                commands::trackers::run_associate(id, &db)
            }
            crate::cli::TrackerCommand::Disassociate { id, db } => {
                commands::trackers::run_disassociate(id, &db)
            }
            crate::cli::TrackerCommand::Options { provider } => {
                commands::trackers::run_options(provider)
            }
            crate::cli::TrackerCommand::ListBroadcasts {
                query,
                limit,
                provider,
            } => commands::trackers::run_list_broadcasts(
                query.as_deref(),
                limit,
                provider,
            ),
            crate::cli::TrackerCommand::Run {
                id,
                db,
                force,
                all,
                max_games,
                max_seconds,
            } => commands::trackers::run_run(
                id,
                db.as_deref(),
                force,
                all,
                max_games,
                max_seconds,
            ),
        },
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}
