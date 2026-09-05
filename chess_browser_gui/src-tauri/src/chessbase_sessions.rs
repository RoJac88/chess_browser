//! Thin shim — the generic `SessionCache` now lives in `session_cache.rs`.
//! This file retains the original public path (`crate::chessbase_sessions::ChessbaseSessionCache`)
//! so `AppState` and existing imports keep working.

pub use crate::session_cache::ChessbaseSessionCache;
