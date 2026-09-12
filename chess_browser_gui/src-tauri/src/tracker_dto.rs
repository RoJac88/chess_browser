//! TypeScript-facing shapes for the tracker settings surface. Core tracker
//! types are deliberately GUI-agnostic (no `specta::Type`), so the wire shapes
//! are mirrored here with explicit conversions, following `dto.rs`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use chess_browser_core::{
    Association, Color, ExtraKind, GameFilters, JsonScalar, Provider, TimeControl, Tracker,
    TrackerSpec, Variant,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderDto {
    Lichess,
    ChessCom,
}

impl ProviderDto {
    pub fn to_core(self) -> Provider {
        match self {
            Self::Lichess => Provider::Lichess,
            Self::ChessCom => Provider::ChessCom,
        }
    }

    pub fn from_core(provider: Provider) -> Self {
        match provider {
            Provider::Lichess => Self::Lichess,
            Provider::ChessCom => Self::ChessCom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ResourceTypeDto {
    PlayerGames,
    BroadcastGames,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TimeControlDto {
    UltraBullet,
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Correspondence,
}

impl TimeControlDto {
    pub fn to_core(self) -> TimeControl {
        match self {
            Self::UltraBullet => TimeControl::UltraBullet,
            Self::Bullet => TimeControl::Bullet,
            Self::Blitz => TimeControl::Blitz,
            Self::Rapid => TimeControl::Rapid,
            Self::Classical => TimeControl::Classical,
            Self::Correspondence => TimeControl::Correspondence,
        }
    }

    pub fn from_core(time_control: TimeControl) -> Self {
        match time_control {
            TimeControl::UltraBullet => Self::UltraBullet,
            TimeControl::Bullet => Self::Bullet,
            TimeControl::Blitz => Self::Blitz,
            TimeControl::Rapid => Self::Rapid,
            TimeControl::Classical => Self::Classical,
            TimeControl::Correspondence => Self::Correspondence,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum VariantDto {
    Standard,
    Chess960,
    Crazyhouse,
    Antichess,
    Atomic,
    Horde,
    KingOfTheHill,
    RacingKings,
    ThreeCheck,
}

impl VariantDto {
    pub fn to_core(self) -> Variant {
        match self {
            Self::Standard => Variant::Standard,
            Self::Chess960 => Variant::Chess960,
            Self::Crazyhouse => Variant::Crazyhouse,
            Self::Antichess => Variant::Antichess,
            Self::Atomic => Variant::Atomic,
            Self::Horde => Variant::Horde,
            Self::KingOfTheHill => Variant::KingOfTheHill,
            Self::RacingKings => Variant::RacingKings,
            Self::ThreeCheck => Variant::ThreeCheck,
        }
    }

    pub fn from_core(variant: Variant) -> Self {
        match variant {
            Variant::Standard => Self::Standard,
            Variant::Chess960 => Self::Chess960,
            Variant::Crazyhouse => Self::Crazyhouse,
            Variant::Antichess => Self::Antichess,
            Variant::Atomic => Self::Atomic,
            Variant::Horde => Self::Horde,
            Variant::KingOfTheHill => Self::KingOfTheHill,
            Variant::RacingKings => Self::RacingKings,
            Variant::ThreeCheck => Self::ThreeCheck,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ExtraKindDto {
    Flag,
    Number,
    Text,
}

impl ExtraKindDto {
    pub fn from_core(kind: ExtraKind) -> Self {
        match kind {
            ExtraKind::Flag => Self::Flag,
            ExtraKind::Number => Self::Number,
            ExtraKind::Text => Self::Text,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct GameFiltersDto {
    #[specta(type = Option<specta_typescript::Number>)]
    pub since: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub until: Option<i64>,
    pub max: Option<u32>,
    pub time_controls: Vec<TimeControlDto>,
    pub variants: Vec<VariantDto>,
    pub rated: Option<bool>,
    pub color: Option<Color>,
    pub opponent: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, JsonScalar>,
}

impl GameFiltersDto {
    pub fn to_core(&self) -> GameFilters {
        GameFilters {
            since: self.since,
            until: self.until,
            max: self.max,
            time_controls: self.time_controls.iter().map(|t| t.to_core()).collect(),
            variants: self.variants.iter().map(|v| v.to_core()).collect(),
            rated: self.rated,
            color: self.color,
            opponent: self.opponent.clone().filter(|value| !value.is_empty()),
            extra: self.extra.clone(),
        }
    }

    pub fn from_core(filters: &GameFilters) -> Self {
        Self {
            since: filters.since,
            until: filters.until,
            max: filters.max,
            time_controls: filters.time_controls.iter().copied().map(TimeControlDto::from_core).collect(),
            variants: filters.variants.iter().copied().map(VariantDto::from_core).collect(),
            rated: filters.rated,
            color: filters.color,
            opponent: filters.opponent.clone(),
            extra: filters.extra.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackerSpecDto {
    pub resource_type: ResourceTypeDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broadcast: Option<String>,
    pub filters: GameFiltersDto,
}

impl TrackerSpecDto {
    pub fn from_core(spec: &TrackerSpec) -> Self {
        match spec {
            TrackerSpec::PlayerGames { username, filters } => Self {
                resource_type: ResourceTypeDto::PlayerGames,
                username: Some(username.clone()),
                broadcast: None,
                filters: GameFiltersDto::from_core(filters),
            },
            TrackerSpec::BroadcastGames { broadcast, filters } => Self {
                resource_type: ResourceTypeDto::BroadcastGames,
                username: None,
                broadcast: Some(broadcast.clone()),
                filters: GameFiltersDto::from_core(filters),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackerInputDto {
    pub name: String,
    pub provider: ProviderDto,
    pub spec: TrackerSpecDto,
    #[specta(type = specta_typescript::Number)]
    pub stale_after_secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AssociationDto {
    pub database_path: String,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_run_at: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
    #[specta(type = specta_typescript::Number)]
    pub games_imported_total: i64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub next_attempt_at: Option<i64>,
    #[specta(type = specta_typescript::Number)]
    pub consecutive_failures: i64,
}

impl AssociationDto {
    pub fn from_core(association: &Association) -> Self {
        Self {
            database_path: association.database_path.to_string_lossy().to_string(),
            last_run_at: association.last_run_at,
            last_success_at: association.last_success_at,
            last_error: association.last_error.clone(),
            games_imported_total: association.games_imported_total,
            next_attempt_at: association.next_attempt_at,
            consecutive_failures: association.consecutive_failures,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackerDto {
    #[specta(type = specta_typescript::Number)]
    pub id: i64,
    pub name: String,
    pub provider: ProviderDto,
    pub spec: TrackerSpecDto,
    #[specta(type = specta_typescript::Number)]
    pub stale_after_secs: i64,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    pub associations: Vec<AssociationDto>,
}

impl TrackerDto {
    pub fn from_core(tracker: Tracker, associations: &[Association]) -> Self {
        Self {
            id: tracker.id.0,
            name: tracker.name,
            provider: ProviderDto::from_core(tracker.provider),
            spec: TrackerSpecDto::from_core(&tracker.spec),
            stale_after_secs: tracker.stale_after_secs,
            created_at: tracker.created_at,
            updated_at: tracker.updated_at,
            associations: associations
                .iter()
                .map(AssociationDto::from_core)
                .collect(),
        }
    }
}

/// A tracker associated with one database, with the due/staleness state the
/// database pane needs for its banner and toolbar badge. `is_due` is computed
/// by the core engine's `Association::is_due` so the UI never re-implements
/// (or mismatches) the staleness rules.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseTrackerDto {
    #[specta(type = specta_typescript::Number)]
    pub tracker_id: i64,
    pub name: String,
    pub provider: ProviderDto,
    pub resource_type: ResourceTypeDto,
    pub target: String,
    pub is_due: bool,
    /// True while a run holds this tracker's cross-process lease.
    pub is_running: bool,
    #[specta(type = Option<specta_typescript::Number>)]
    pub running_since: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_run_at: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
    #[specta(type = specta_typescript::Number)]
    pub games_imported_total: i64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub next_attempt_at: Option<i64>,
    #[specta(type = specta_typescript::Number)]
    pub consecutive_failures: i64,
}

impl DatabaseTrackerDto {
    pub fn from_core(
        tracker: &Tracker,
        association: &Association,
        now: i64,
        running_since: Option<i64>,
    ) -> Self {
        let (resource_type, target) = match &tracker.spec {
            TrackerSpec::PlayerGames { username, .. } => {
                (ResourceTypeDto::PlayerGames, username.clone())
            }
            TrackerSpec::BroadcastGames { broadcast, .. } => {
                (ResourceTypeDto::BroadcastGames, broadcast.clone())
            }
        };
        Self {
            tracker_id: tracker.id.0,
            name: tracker.name.clone(),
            provider: ProviderDto::from_core(tracker.provider),
            resource_type,
            target,
            is_due: association.is_due(tracker.stale_after_secs, now, false),
            is_running: running_since.is_some(),
            running_since,
            last_run_at: association.last_run_at,
            last_success_at: association.last_success_at,
            last_error: association.last_error.clone(),
            games_imported_total: association.games_imported_total,
            next_attempt_at: association.next_attempt_at,
            consecutive_failures: association.consecutive_failures,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtraOptionDto {
    pub key: String,
    pub kind: ExtraKindDto,
    pub description: String,
}

/// One round preview for broadcast discovery cards.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundDto {
    pub id: String,
    pub name: String,
    pub url: String,
    #[specta(type = Option<specta_typescript::Number>)]
    pub starts_at: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub finished_at: Option<i64>,
    pub ongoing: bool,
}

/// Rich broadcast preview for the GUI picker: title/status/rounds/dates
/// plus the tour context the cards can grow into.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastSummaryDto {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub url: String,
    #[specta(type = Option<specta_typescript::Number>)]
    pub rounds: Option<i64>,
    #[specta(type = specta_typescript::Number)]
    pub finished_rounds: i64,
    pub active: bool,
    #[specta(type = Option<specta_typescript::Number>)]
    pub starts_at: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub tier: Option<u32>,
    pub image: Option<String>,
    #[specta(type = Vec<specta_typescript::Number>)]
    pub dates: Vec<i64>,
    pub group: Option<String>,
    pub format: Option<String>,
    pub time_control: Option<String>,
    pub location: Option<String>,
    pub players: Option<String>,
    pub rounds_detail: Vec<BroadcastRoundDto>,
}

impl BroadcastSummaryDto {
    pub fn from_core(summary: &chess_browser_core::BroadcastSummary) -> Self {
        Self {
            id: summary.id.clone(),
            name: summary.name.clone(),
            slug: summary.slug.clone(),
            url: summary.url.clone(),
            rounds: summary.rounds.map(|rounds| rounds as i64),
            finished_rounds: summary.finished_rounds as i64,
            active: summary.active,
            starts_at: summary.starts_at,
            tier: summary.tier,
            image: summary.image.clone(),
            dates: summary.dates.clone(),
            group: summary.group.clone(),
            format: summary.format.clone(),
            time_control: summary.time_control.clone(),
            location: summary.location.clone(),
            players: summary.players.clone(),
            rounds_detail: summary
                .rounds_detail
                .iter()
                .map(|round| BroadcastRoundDto {
                    id: round.id.clone(),
                    name: round.name.clone(),
                    url: round.url.clone(),
                    starts_at: round.starts_at,
                    finished_at: round.finished_at,
                    ongoing: round.ongoing,
                })
                .collect(),
        }
    }
}

/// One page of the `/api/broadcast/top` browse interface.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TopBroadcastsDto {
    pub active: Vec<BroadcastSummaryDto>,
    pub past: Vec<BroadcastSummaryDto>,
    #[specta(type = specta_typescript::Number)]
    pub current_page: i64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub next_page: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub previous_page: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackerCapabilitiesDto {
    pub supports_incremental: bool,
    pub player_scoped: bool,
    pub supports_rated: bool,
    pub time_controls: Vec<TimeControlDto>,
    pub variants: Vec<VariantDto>,
    pub extra: Vec<ExtraOptionDto>,
}
