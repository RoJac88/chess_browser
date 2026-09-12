//! Persisted tracker model: what to fetch (provider + resource spec +
//! filters) and the per-database association (cursor + run bookkeeping).
//!
//! Trackers are global (the `trackers.db` store) and independent of any one
//! database. A tracker is *associated* with one or more CBDB databases
//! many-to-many; the cursor and staleness state live on the association
//! because each database has its own import frontier.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::types::{Color, JsonScalar, TimeControl, Variant};

/// Stable identifier of a tracker in the global store.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct TrackerId(pub i64);

impl std::fmt::Display for TrackerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// External game source. Lichess and chess.com are implemented; each is a
/// variant plus an adapter, with no store/engine/CLI shape change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Lichess,
    ChessCom,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lichess => "lichess",
            Self::ChessCom => "chess_com",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "lichess" => Some(Self::Lichess),
            "chess_com" | "chesscom" | "chess-com" | "chess.com" => Some(Self::ChessCom),
            _ => None,
        }
    }
}

impl std::fmt::Display for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which external resource a tracker follows. This is the extensibility
/// point: `event_games`, `broadcast`, `study` and `team_games` are new
/// variants with their own target/filters/cursor, sharing the same engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceType {
    PlayerGames,
    BroadcastGames,
}

impl ResourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlayerGames => "player_games",
            Self::BroadcastGames => "broadcast_games",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "player_games" => Some(Self::PlayerGames),
            "broadcast_games" | "broadcasts" | "broadcast" => Some(Self::BroadcastGames),
            _ => None,
        }
    }
}

/// Filters over the games a tracker fetches. This is the provider-neutral
/// superset of user intents; a provider's capabilities say which fields it
/// can push down to its API and which the engine must apply after fetching.
/// The `extra` map carries provider-only options (validated against the
/// provider's declared [`crate::tracker::provider::ExtraOption`]s).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameFilters {
    /// Inclusive lower bound on game creation time (epoch milliseconds).
    pub since: Option<i64>,
    /// Inclusive upper bound on game creation time (epoch milliseconds).
    pub until: Option<i64>,
    /// Maximum number of games imported in one run (run budget; requests are
    /// paged internally). Omit for no cap.
    pub max: Option<u32>,
    /// Restrict to these time controls; empty means all.
    #[serde(alias = "perfTypes", alias = "perf_types")]
    pub time_controls: Vec<TimeControl>,
    /// Restrict to these variants; empty means all. `--variant standard` is
    /// how "standard games only" is expressed.
    pub variants: Vec<Variant>,
    /// `Some(true)` rated only, `Some(false)` casual only, `None` both.
    pub rated: Option<bool>,
    /// Restrict to games played as this color.
    pub color: Option<Color>,
    /// Restrict to games against this opponent username.
    pub opponent: Option<String>,
    /// Provider-only options, keyed by the provider's declared option keys.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, JsonScalar>,
}

impl GameFilters {
    /// True when no filter field is set (provider-only options included).
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// Resource-specific target plus filters. A discriminated union rather than
/// one generic filter schema, because per-resource filters differ enough that
/// providers (e.g. chess.com, which cannot filter server-side) would
/// constantly violate a shared shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "resourceType", rename_all = "snake_case")]
pub enum TrackerSpec {
    #[serde(rename_all = "camelCase")]
    PlayerGames {
        username: String,
        #[serde(default)]
        filters: GameFilters,
    },
    /// A Lichess broadcast (relay event): one tournament tour, all of whose
    /// finished rounds are imported. `broadcast` holds the 8-character tour id
    /// (normalized from a URL or id at creation time).
    #[serde(rename_all = "camelCase")]
    BroadcastGames {
        broadcast: String,
        #[serde(default)]
        filters: GameFilters,
    },
}

impl TrackerSpec {
    pub fn resource_type(&self) -> ResourceType {
        match self {
            Self::PlayerGames { .. } => ResourceType::PlayerGames,
            Self::BroadcastGames { .. } => ResourceType::BroadcastGames,
        }
    }

    pub fn player_games(username: impl Into<String>, filters: GameFilters) -> Self {
        Self::PlayerGames {
            username: username.into(),
            filters,
        }
    }

    pub fn broadcast_games(broadcast: impl Into<String>, filters: GameFilters) -> Self {
        Self::BroadcastGames {
            broadcast: broadcast.into(),
            filters,
        }
    }

    /// The filters carried by this spec (empty for resources without any).
    pub fn filters(&self) -> &GameFilters {
        match self {
            Self::PlayerGames { filters, .. } | Self::BroadcastGames { filters, .. } => filters,
        }
    }

    /// The tracked player's username, when the resource is player-oriented.
    /// Used by client-side color/opponent filtering. Broadcasts have no single
    /// target player, so this is `None`.
    pub fn player_username(&self) -> Option<&str> {
        match self {
            Self::PlayerGames { username, .. } => Some(username),
            Self::BroadcastGames { .. } => None,
        }
    }

    /// The broadcast tour id, when the resource is a broadcast.
    pub fn broadcast(&self) -> Option<&str> {
        match self {
            Self::BroadcastGames { broadcast, .. } => Some(broadcast),
            Self::PlayerGames { .. } => None,
        }
    }
}

/// A configured tracker. Associations are stored separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracker {
    pub id: TrackerId,
    pub name: String,
    pub provider: Provider,
    pub spec: TrackerSpec,
    /// A tracker is stale once this many seconds have elapsed since its
    /// association's last run.
    pub stale_after_secs: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Tracker {
    pub fn resource_type(&self) -> ResourceType {
        self.spec.resource_type()
    }

    /// True when the association should run: never run, or enough time has
    /// elapsed since the last run. `force` bypasses the check.
    pub fn is_stale(&self, last_run_at: Option<i64>, now: i64, force: bool) -> bool {
        if force {
            return true;
        }
        match last_run_at {
            None => true,
            Some(last) => now.saturating_sub(last) >= self.stale_after_secs,
        }
    }
}

/// One tracker <-> database association. `cursor_json` is an opaque,
/// provider-specific blob used to resume an incremental fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Association {
    pub tracker_id: TrackerId,
    pub database_path: PathBuf,
    pub cursor_json: Option<String>,
    pub last_run_at: Option<i64>,
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
    pub games_imported_total: i64,
    /// Epoch seconds before which a partial/failed run should not be retried
    /// (short backoff after a partial import, exponential after failures).
    pub next_attempt_at: Option<i64>,
    /// Consecutive failed runs, reset on any successful or partial run. Drives
    /// the error backoff.
    pub consecutive_failures: i64,
}

impl Association {
    pub fn cursor(&self) -> Option<&str> {
        self.cursor_json.as_deref()
    }

    /// Whether the association should run now. True when it has never run, a
    /// scheduled retry has come due, or the tracker's staleness window has
    /// elapsed. `force` bypasses every check.
    pub fn is_due(&self, stale_after_secs: i64, now: i64, force: bool) -> bool {
        if force {
            return true;
        }
        if let Some(retry_at) = self.next_attempt_at
            && now >= retry_at
        {
            return true;
        }
        match self.last_run_at {
            None => true,
            Some(last) => now.saturating_sub(last) >= stale_after_secs,
        }
    }
}

/// A tracker with all its database associations (for `tracker list`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerWithAssociations {
    pub tracker: Tracker,
    pub associations: Vec<Association>,
}

/// What a single tracker run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunOutcome {
    /// The association was fresh and `--force` was not set.
    Fresh,
    /// Another run (GUI task or CLI) currently holds the tracker's run lease.
    AlreadyRunning,
    /// Fetched and imported, possibly across several pages. `complete` is
    /// false when a run cap (games or wall-clock) stopped the run with more
    /// work remaining, in which case the association stays due for a resume.
    Ran {
        fetched: usize,
        added: u32,
        restored: u32,
        skipped: u32,
        pages: u32,
        complete: bool,
    },
}

/// Progress emitted after each page of a run, for long backfills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerProgress {
    pub pages_done: u32,
    pub fetched_total: usize,
    pub added_total: u32,
}

/// Result of running one tracker against one database association.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerRunReport {
    pub tracker_id: TrackerId,
    pub tracker_name: String,
    pub database_path: PathBuf,
    pub outcome: RunOutcome,
}
