//! External-integration trackers: configure a query against an external chess
//! provider (Lichess and chess.com today), associate it with one or more CBDB
//! databases, and incrementally import new games reusing the normal dedup
//! machinery.
//!
//! Layout:
//! - [`model`] — persisted tracker/association types and resource specs.
//! - [`store`] — the global `trackers.db` CRUD.
//! - [`provider`] — provider adapter trait + capability descriptors.
//! - [`lichess`] — the Lichess adapter.
//! - [`chesscom`] — the chess.com PubAPI adapter.
//! - [`broadcasts`] — the Lichess broadcast (relay event) resource.
//! - [`engine`] — run a tracker against one database (staleness, cursor).

pub mod broadcasts;
pub mod chesscom;
pub mod engine;
pub mod lichess;
pub mod model;
pub mod provider;
pub mod store;

#[cfg(feature = "providers")]
mod http;

pub use engine::{
    Clock, RunContext, RunLimits, SystemClock, purge_tracker_from_databases,
    run_due_for_database, run_tracker,
};
pub use model::{
    Association, GameFilters, Provider, ResourceType, RunOutcome, Tracker, TrackerId,
    TrackerProgress, TrackerRunReport, TrackerSpec, TrackerWithAssociations,
};
pub use provider::{
    ExtraKind, ExtraOption, FetchResult, FilterSupport, GameProvider, HttpTransport,
    ProviderCapabilities, provider_for, validate_filters,
};
pub use store::{RUN_LEASE_TTL_SECS, TrackerStore};

pub use broadcasts::{
    BroadcastRoundSummary, BroadcastSummary, TopBroadcastsPage, list_broadcasts,
    list_top_broadcasts, normalize_broadcast_id,
};

#[cfg(feature = "providers")]
pub use http::UreqTransport;
