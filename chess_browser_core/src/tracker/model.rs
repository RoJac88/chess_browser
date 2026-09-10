//! Persisted tracker model: what to fetch (provider + resource spec +
//! filters) and the per-database association (cursor + run bookkeeping).
//!
//! Trackers are global (the `trackers.db` store) and independent of any one
//! database. A tracker is *associated* with one or more CBDB databases
//! many-to-many; the cursor and staleness state live on the association
//! because each database has its own import frontier.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::types::Color;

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

/// External game source. Only Lichess is implemented; chess.com is a new
/// variant plus an adapter, with no store/engine/CLI shape change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Lichess,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lichess => "lichess",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "lichess" => Some(Self::Lichess),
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
}

impl ResourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlayerGames => "player_games",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "player_games" => Some(Self::PlayerGames),
            _ => None,
        }
    }
}

/// Lichess perf types (game speeds). Ordered roughly by time control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PerfType {
    UltraBullet,
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Correspondence,
}

impl PerfType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UltraBullet => "ultraBullet",
            Self::Bullet => "bullet",
            Self::Blitz => "blitz",
            Self::Rapid => "rapid",
            Self::Classical => "classical",
            Self::Correspondence => "correspondence",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ultraBullet" | "ultrabullet" => Some(Self::UltraBullet),
            "bullet" => Some(Self::Bullet),
            "blitz" => Some(Self::Blitz),
            "rapid" => Some(Self::Rapid),
            "classical" => Some(Self::Classical),
            "correspondence" => Some(Self::Correspondence),
            _ => None,
        }
    }
}

impl std::fmt::Display for PerfType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Filters over the games a tracker fetches. This is the provider-agnostic
/// superset; a provider's capabilities say which fields it can push down to
/// its API and which the engine must apply after fetching.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameFilters {
    /// Inclusive lower bound on game creation time (epoch milliseconds).
    pub since: Option<i64>,
    /// Inclusive upper bound on game creation time (epoch milliseconds).
    pub until: Option<i64>,
    /// Maximum number of games fetched in one run.
    pub max: Option<u32>,
    /// Restrict to these perf types; empty means all.
    pub perf_types: Vec<PerfType>,
    /// `Some(true)` rated only, `Some(false)` casual only, `None` both.
    pub rated: Option<bool>,
    /// Restrict to games played as this color.
    pub color: Option<Color>,
    /// Restrict to games against this opponent username.
    pub opponent: Option<String>,
}

impl GameFilters {
    /// True when no field is set.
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
}

impl TrackerSpec {
    pub fn resource_type(&self) -> ResourceType {
        match self {
            Self::PlayerGames { .. } => ResourceType::PlayerGames,
        }
    }

    pub fn player_games(username: impl Into<String>, filters: GameFilters) -> Self {
        Self::PlayerGames {
            username: username.into(),
            filters,
        }
    }

    /// The filters carried by this spec (empty for resources without any).
    pub fn filters(&self) -> &GameFilters {
        match self {
            Self::PlayerGames { filters, .. } => filters,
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
}

impl Association {
    pub fn cursor(&self) -> Option<&str> {
        self.cursor_json.as_deref()
    }
}

/// A tracker with all its database associations (for `tracker list`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerWithAssociations {
    pub tracker: Tracker,
    pub associations: Vec<Association>,
}

/// What a single tracker run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// The association was fresh and `--force` was not set.
    Fresh,
    /// Fetched and imported.
    Ran {
        fetched: usize,
        added: u32,
        restored: u32,
        skipped: u32,
    },
}

/// Result of running one tracker against one database association.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerRunReport {
    pub tracker_id: TrackerId,
    pub tracker_name: String,
    pub database_path: PathBuf,
    pub outcome: RunOutcome,
}
