//! Provider adapters: the behavior behind a [`Provider`] enum variant.
//!
//! The enum is the persisted/wire identity; adapters implement
//! [`GameProvider`] and are selected by [`provider_for`]. HTTP is injected
//! through [`HttpTransport`] so adapter logic is testable without a network
//! and the concrete client can stay feature-gated.

use crate::Result;
use crate::types::ExternalGame;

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
/// `false` must be applied by the caller after fetching (chess.com archives,
/// for instance, support no server-side filtering).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterSupport {
    pub since: bool,
    pub until: bool,
    pub max: bool,
    pub perf_types: bool,
    pub rated: bool,
    pub color: bool,
    pub opponent: bool,
}

/// What a provider/resource combination can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderCapabilities {
    /// Whether the resource supports an incremental "only since X" fetch.
    pub supports_incremental: bool,
    pub server_side: FilterSupport,
}

/// Behavior of one provider. Selected from the [`Provider`] enum via
/// [`provider_for`], so dispatch stays static per provider while remaining
/// open to new providers.
pub trait GameProvider {
    fn provider(&self) -> Provider;

    /// What this provider can do for `spec`.
    fn capabilities(&self, spec: &TrackerSpec) -> ProviderCapabilities;

    /// Fetches games for `spec`, resuming from `cursor` (opaque JSON written
    /// by a previous run). On success returns the games and the next cursor.
    fn fetch(
        &self,
        spec: &TrackerSpec,
        cursor: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<FetchResult>;
}

/// Resolves the adapter for a provider enum variant.
pub fn provider_for(provider: Provider) -> &'static dyn GameProvider {
    match provider {
        Provider::Lichess => &super::lichess::LICHESS,
    }
}
