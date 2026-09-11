use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "chess_browser_cli",
    about = "A CLI tool for processing chess PGN files"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// A single board-search index selectable on the command line.
#[derive(ValueEnum, Clone, Copy, Debug)]
pub enum IndexArg {
    /// Exact-position index (positions directory)
    Positions,
    /// Piece-square mask index (mask directory)
    Mask,
}

/// Which indexes to leave dirty during import. Advanced / testing knob.
#[derive(ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeferIndexesArg {
    /// Build both indexes inline (default)
    #[default]
    None,
    /// Skip the exact position index
    Positions,
    /// Skip the piece-square mask index
    Mask,
    /// Skip both indexes (default when --defer-indexes is present without a value)
    All,
}

// The tracker subcommand carries many option fields; boxing it would force
// dereferencing through the whole dispatch, and `Command` is built once per
// invocation, so the size difference is harmless.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
pub enum Command {
    /// Import and process a PGN file into a database
    Import {
        /// Path to the database directory
        db_path: PathBuf,
        /// Path to the PGN file
        pgn_file: PathBuf,
        /// zstd compression level for stored game records (1 = fastest,
        /// 22 = smallest). Omit to use the database's stored default
        /// (see set-compression-level; built-in default 3). Tiny or
        /// non-shrinking payloads are always stored raw regardless.
        #[arg(long, value_parser = clap::value_parser!(i32).range(1..=22))]
        compression_level: Option<i32>,
        /// Defer building board-search indexes until a manual reindex.
        /// When present without a value it defers all indexes; otherwise
        /// choose which to defer. Advanced / testing knob — the GUI always
        /// builds both inline.
        #[arg(
            long,
            value_enum,
            num_args = 0..=1,
            default_value_t = DeferIndexesArg::None,
            default_missing_value = "all"
        )]
        defer_indexes: DeferIndexesArg,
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
    /// Opening-book statistics for a position: which moves were played,
    /// how often, with which results and rating performance
    Book {
        /// Path to the database directory
        db_path: PathBuf,
        /// FEN string of the position to look up
        fen: String,
        /// Maximum number of continuation moves to show (default 20)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Query by piece-square mask (e.g. wNf3 bKg8)
    QueryMask {
        /// Path to the database directory
        db_path: PathBuf,
        /// Piece-square constraints (e.g. wNf3, bKg8)
        constraints: Vec<String>,
    },
    /// Upgrade an old database format to the current version, in place
    Migrate {
        /// Path to the database directory
        db_path: PathBuf,
        /// Report what would change without touching the database
        #[arg(long)]
        dry_run: bool,
    },
    /// Show database health: storage, compression, maintenance and integrity
    Status {
        /// Path to the database directory
        db_path: PathBuf,
        /// Emit the machine-readable report instead of formatted text
        #[arg(long)]
        json: bool,
    },
    /// Check database integrity: headers, checksums and cross-file structure
    Verify {
        /// Path to the database directory
        db_path: PathBuf,
        /// Decode every game record, verifying each record checksum
        #[arg(long)]
        deep: bool,
        /// Emit the machine-readable report instead of formatted text
        #[arg(long)]
        json: bool,
    },
    /// Physically remove soft-deleted games and rebuild the indexes
    Purge {
        /// Path to the database directory
        db_path: PathBuf,
        /// Skip the confirmation prompt (required when stdin is not a TTY)
        #[arg(long)]
        yes: bool,
    },
    /// Merge index segments into one per index, pruning stale postings
    Compact {
        /// Path to the database directory
        db_path: PathBuf,
    },
    /// Reclaim free space inside metadata.db
    Vacuum {
        /// Path to the database directory
        db_path: PathBuf,
    },
    /// Rebuild board-search indexes (stale ones by default)
    Reindex {
        /// Path to the database directory
        db_path: PathBuf,
        /// Which index to rebuild; omit to rebuild all stale indexes
        #[arg(value_enum)]
        index: Option<IndexArg>,
        /// Rebuild even when the selected index is not stale
        #[arg(long)]
        force: bool,
    },
    /// Show or change the database's default compression level for imports
    SetCompressionLevel {
        /// Path to the database directory
        db_path: PathBuf,
        /// New zstd level (1 = fastest/largest, 22 = slowest/smallest).
        /// Omit to reset to the built-in default (3).
        #[arg(value_parser = clap::value_parser!(i32).range(1..=22))]
        level: Option<i32>,
    },
    /// Manage external-API trackers and their database associations
    Tracker {
        #[command(subcommand)]
        command: TrackerCommand,
    },
}

// ─── Tracker CLI ────────────────────────────────────────────────────────────

/// Provider names accepted on the command line.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProviderArg {
    #[default]
    Lichess,
    #[value(name = "chesscom", alias = "chess-com")]
    ChessCom,
}

/// Provider-neutral game speeds accepted by `--speed` (`--perf` alias).
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedArg {
    UltraBullet,
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Correspondence,
}

/// Provider-neutral variants accepted by `--variant`.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantArg {
    #[value(name = "standard")]
    Standard,
    #[value(name = "chess960")]
    Chess960,
    #[value(name = "crazyhouse")]
    Crazyhouse,
    #[value(name = "antichess")]
    Antichess,
    #[value(name = "atomic")]
    Atomic,
    #[value(name = "horde")]
    Horde,
    #[value(name = "king-of-the-hill")]
    KingOfTheHill,
    #[value(name = "racing-kings")]
    RacingKings,
    #[value(name = "three-check")]
    ThreeCheck,
}

/// Color filter accepted by `--color`.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorArg {
    White,
    Black,
}

/// Game filters shared by `create` and `update`. On `update`, only the fields
/// actually provided are replaced.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct FilterArgs {
    /// Only these game speeds (comma-separated or repeated); omit for all.
    /// `--perf` is accepted as an alias for `--speed`.
    #[arg(
        long = "speed",
        visible_alias = "perf",
        value_enum,
        value_delimiter = ','
    )]
    pub speed: Vec<SpeedArg>,
    /// Only these variants (comma-separated or repeated); omit for all.
    /// `--variant standard` restricts to standard chess.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub variant: Vec<VariantArg>,
    /// Only rated games
    #[arg(long, conflicts_with = "casual")]
    pub rated: bool,
    /// Only casual games
    #[arg(long, conflicts_with = "rated")]
    pub casual: bool,
    /// Only games played as this color
    #[arg(long, value_enum)]
    pub color: Option<ColorArg>,
    /// Only games against this opponent
    #[arg(long)]
    pub opponent: Option<String>,
    /// Only games on/after this date (YYYY-MM-DD). Omit to track only games
    /// finished after the first run; pass an explicit date to backfill history.
    #[arg(long)]
    pub since: Option<String>,
    /// Only games on/before this date (YYYY-MM-DD)
    #[arg(long)]
    pub until: Option<String>,
    /// Maximum number of games imported per run
    #[arg(long)]
    pub max: Option<u32>,
    /// Provider-specific extra filter as KEY=VALUE (repeatable; last value wins).
    /// Values are `true`/`false` for flags, integers for numbers, anything
    /// else as text. Run `tracker options --provider <name>` to list the
    /// accepted keys for a provider (Lichess: `analysed`, `clocks`, `evals`;
    /// chess.com: none).
    #[arg(long = "provider-option", value_name = "KEY=VALUE")]
    pub provider_options: Vec<String>,
}

#[derive(Subcommand)]
pub enum TrackerCommand {
    /// Create a tracker (unassociated)
    Create {
        /// Unique tracker name
        #[arg(long)]
        name: String,
        /// External provider
        #[arg(long, value_enum, default_value_t = ProviderArg::Lichess)]
        provider: ProviderArg,
        /// Player username to follow (exactly one of --player/--broadcast)
        #[arg(long)]
        player: Option<String>,
        /// Lichess broadcast tour to follow by id or URL, e.g.
        /// `AbCd1234` or `https://lichess.org/broadcast/event/AbCd1234`
        /// (exactly one of --player/--broadcast)
        #[arg(long)]
        broadcast: Option<String>,
        #[command(flatten)]
        filters: FilterArgs,
        /// How long the tracker stays fresh, e.g. 30m, 6h, 7d (default 24h)
        #[arg(long, default_value = "24h")]
        stale_after: String,
    },
    /// List trackers and their database associations
    List {
        /// Only show trackers associated with this database
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Show one tracker
    Show {
        /// Tracker id
        id: i64,
    },
    /// Update a tracker's name, player/filters or staleness
    Update {
        /// Tracker id
        id: i64,
        /// New name
        #[arg(long)]
        name: Option<String>,
        /// New player username (player trackers only)
        #[arg(long)]
        player: Option<String>,
        /// New broadcast tour id or URL (broadcast trackers only)
        #[arg(long)]
        broadcast: Option<String>,
        #[command(flatten)]
        filters: FilterArgs,
        /// New freshness window, e.g. 30m, 6h, 7d
        #[arg(long)]
        stale_after: Option<String>,
    },
    /// Delete a tracker and remove its tracked-by attribution
    Delete {
        /// Tracker id
        id: i64,
    },
    /// Associate a tracker with a CBDB database
    Associate {
        /// Tracker id
        id: i64,
        /// Path to the CBDB database directory
        #[arg(long)]
        db: PathBuf,
    },
    /// Remove a tracker/database association
    Disassociate {
        /// Tracker id
        id: i64,
        /// Path to the CBDB database directory
        #[arg(long)]
        db: PathBuf,
    },
    /// List the provider-specific options accepted by `--provider-option`
    Options {
        /// External provider to describe
        #[arg(long, value_enum, default_value_t = ProviderArg::Lichess)]
        provider: ProviderArg,
    },
    /// Discover Lichess broadcasts (relay events) to track
    ListBroadcasts {
        /// Search recent official broadcasts by name instead of listing
        #[arg(long)]
        query: Option<String>,
        /// Maximum number of broadcasts to show (default 20, max 100)
        #[arg(long)]
        limit: Option<usize>,
        /// External provider (broadcasts are Lichess-only)
        #[arg(long, value_enum, default_value_t = ProviderArg::Lichess)]
        provider: ProviderArg,
    },
    /// Run a tracker against its associated database(s)
    Run {
        /// Tracker id
        id: i64,
        /// Limit the run to this database (required when the tracker has
        /// more than one association)
        #[arg(long)]
        db: Option<PathBuf>,
        /// Run even when the association is not due
        #[arg(long)]
        force: bool,
        /// Ignore the default per-run cap (and run to exhaustion); a tracker's
        /// stored --max still applies
        #[arg(long)]
        all: bool,
        /// Cap games imported in this run (default 10000)
        #[arg(long, value_name = "N")]
        max_games: Option<u64>,
        /// Cap this run's wall-clock time in seconds (default 600)
        #[arg(long, value_name = "SECS")]
        max_seconds: Option<u64>,
    },
}
