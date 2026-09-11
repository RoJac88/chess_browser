//! Provider adapters: the behavior behind a [`Provider`] enum variant.
//!
//! The enum is the persisted/wire identity; adapters implement
//! [`GameProvider`] and are selected by [`provider_for`]. HTTP is injected
//! through [`HttpTransport`] so adapter logic is testable without a network
//! and the concrete client can stay feature-gated.

use crate::Result;
use crate::types::{ExternalGame, JsonScalar, TimeControl, Variant};

use super::model::{Provider, TrackerSpec};

/// Raw response returned by an [`HttpTransport`].
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub retry_after_secs: Option<u64>,
    pub body: String,
}

/// Minimal blocking HTTP GET abstraction. The default implementation is the
/// feature-gated [`crate::tracker::UreqTransport`]; tests provide fakes.
pub trait HttpTransport: Send + Sync {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse>;
}

/// A successful provider fetch.
#[derive(Debug, Clone)]
pub struct FetchResult {
    pub games: Vec<ExternalGame>,
    /// Opaque cursor to persist for the next run. `None` leaves the existing
    /// cursor untouched.
    pub next_cursor: Option<String>,
}

/// Which filter fields a provider can push into its API call. Fields marked
/// `false` must be applied by the engine after fetching (chess.com archives,
/// for instance, support no server-side filtering).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterSupport {
    pub since: bool,
    pub until: bool,
    pub max: bool,
    pub time_controls: bool,
    pub variants: bool,
    pub rated: bool,
    pub color: bool,
    pub opponent: bool,
}

/// The kind of value a provider-only option accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraKind {
    Flag,
    Number,
    Text,
}

impl ExtraKind {
    /// Short hint naming the accepted value shape, for CLI help and errors.
    pub fn value_hint(self) -> &'static str {
        extra_kind_name(self)
    }
}

/// A provider-only filter/option that has no place in the neutral filter set
/// (e.g. Lichess `analysed`). The CLI exposes these as
/// `--provider-option key=value` (see `tracker options` for accepted keys);
/// the engine validates keys and value kinds against this declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtraOption {
    pub key: &'static str,
    pub kind: ExtraKind,
    pub description: &'static str,
}

/// What a provider/resource combination can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderCapabilities {
    /// Whether the resource supports an incremental "only since X" fetch.
    pub supports_incremental: bool,
    pub server_side: FilterSupport,
    /// Time controls this provider can represent at all.
    pub time_controls: &'static [TimeControl],
    /// Variants this provider can represent at all.
    pub variants: &'static [Variant],
    /// Provider-only options accepted in `GameFilters::extra`.
    pub extra: &'static [ExtraOption],
    /// Whether the resource targets a single player, making the neutral
    /// `color`/`opponent` filters meaningful. Broadcast/event resources have
    /// no target player and reject them.
    pub player_scoped: bool,
    /// Whether the neutral `rated` filter is meaningful for this resource.
    pub supports_rated: bool,
}

/// Validates a tracker's filters against a provider's declared capabilities.
/// Rejects values the provider cannot represent and provider options it does
/// not declare (including value-kind mismatches), rather than silently
/// ignoring them.
pub fn validate_filters(spec: &TrackerSpec, capabilities: &ProviderCapabilities) -> Result<()> {
    let filters = spec.filters();
    for time_control in &filters.time_controls {
        if !capabilities.time_controls.contains(time_control) {
            return Err(crate::ChessBrowserError::Tracker(format!(
                "provider does not support the '{time_control}' time control"
            )));
        }
    }
    for variant in &filters.variants {
        if !capabilities.variants.contains(variant) {
            return Err(crate::ChessBrowserError::Tracker(format!(
                "provider does not support the '{variant}' variant"
            )));
        }
    }
    for (key, value) in &filters.extra {
        let Some(option) = capabilities.extra.iter().find(|option| option.key == key) else {
            return Err(crate::ChessBrowserError::Tracker(format!(
                "provider does not support option '{key}'"
            )));
        };
        if !extra_kind_matches(option.kind, value) {
            return Err(crate::ChessBrowserError::Tracker(format!(
                "provider option '{key}' expects {}",
                extra_kind_name(option.kind)
            )));
        }
    }
    if !capabilities.supports_rated && filters.rated.is_some() {
        return Err(crate::ChessBrowserError::Tracker(
            "provider does not support the 'rated' filter".into(),
        ));
    }
    if !capabilities.player_scoped {
        if filters.color.is_some() {
            return Err(crate::ChessBrowserError::Tracker(
                "provider does not support the 'color' filter".into(),
            ));
        }
        if filters.opponent.is_some() {
            return Err(crate::ChessBrowserError::Tracker(
                "provider does not support the 'opponent' filter".into(),
            ));
        }
    }
    Ok(())
}

fn extra_kind_matches(kind: ExtraKind, value: &JsonScalar) -> bool {
    matches!(
        (kind, value),
        (ExtraKind::Flag, JsonScalar::Flag(_))
            | (ExtraKind::Number, JsonScalar::Num(_))
            | (ExtraKind::Text, JsonScalar::Text(_))
    )
}

fn extra_kind_name(kind: ExtraKind) -> &'static str {
    match kind {
        ExtraKind::Flag => "true/false",
        ExtraKind::Number => "a number",
        ExtraKind::Text => "text",
    }
}

/// Behavior of one provider. Selected from the [`Provider`] enum via
/// [`provider_for`], so dispatch stays static per provider while remaining
/// open to new providers.
pub trait GameProvider {
    fn provider(&self) -> Provider;

    /// What this provider can do for `spec`.
    fn capabilities(&self, spec: &TrackerSpec) -> ProviderCapabilities;

    /// Opaque cursor that starts the frontier at `now_ms` (epoch
    /// milliseconds). The engine uses it when an association has never run
    /// and the filters set no `since`, so fresh trackers pick up only new
    /// games; an explicit `--since` takes the history path instead.
    fn seed_cursor(&self, now_ms: i64) -> String;

    /// Fetches one page of games for `spec`, resuming from `cursor` (opaque
    /// JSON written by a previous run). `page_cap` bounds how many games this
    /// call returns; `None` leaves the size to the adapter (honouring
    /// `filters.max`). On success returns the page and the cursor advanced
    /// over the raw page, independent of any client-side filtering.
    fn fetch(
        &self,
        spec: &TrackerSpec,
        cursor: Option<&str>,
        page_cap: Option<u32>,
        transport: &dyn HttpTransport,
    ) -> Result<FetchResult>;
}

/// Resolves the adapter for a provider enum variant.
pub fn provider_for(provider: Provider) -> &'static dyn GameProvider {
    match provider {
        Provider::Lichess => &super::lichess::LICHESS,
        Provider::ChessCom => &super::chesscom::CHESSCOM,
    }
}
