use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "chess_browser",
    about = "A CLI tool for processing chess PGN files"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Import and process a PGN file into a database
    Import {
        /// Path to the database directory
        db_path: PathBuf,
        /// Path to the PGN file
        pgn_file: PathBuf,
    },
    /// List all games in a database
    List {
        /// Path to the database directory
        db_path: PathBuf,
    },
    /// Show/inspect a previously imported game by ID
    Show {
        /// Path to the database directory
        db_path: PathBuf,
        /// Game ID to inspect
        id: u32,
    },
    /// Query the position index by FEN
    QueryPosition {
        /// Path to the database directory
        db_path: PathBuf,
        /// FEN string of the position to look up
        fen: String,
    },
    /// Query by piece-square mask (e.g. wNf3 bKg8)
    QueryMask {
        /// Path to the database directory
        db_path: PathBuf,
        /// Piece-square constraints (e.g. wNf3, bKg8)
        constraints: Vec<String>,
    },
}
