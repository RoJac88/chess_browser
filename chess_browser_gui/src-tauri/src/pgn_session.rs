//! Thin shim — the generic `SessionCache` now lives in `session_cache.rs`.
//! This file retains the original public path (`crate::pgn_session::PgnSessionCache`)
//! so `AppState` and existing imports keep working. New code should import
//! from `crate::session_cache` directly.

pub use crate::session_cache::PgnSessionCache;
