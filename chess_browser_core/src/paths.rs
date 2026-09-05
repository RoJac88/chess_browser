//! Canonical per-user locations for configuration and app-owned data files.
//!
//! Directory names come from etcetera's native app strategy (Windows known
//! folders, Apple standard directories on macOS, XDG elsewhere); we never
//! concatenate app-name segments ourselves. The identity below mirrors the
//! Tauri bundle identifier in
//! `chess_browser_gui/src-tauri/tauri.conf.json` so both crates agree on one
//! app directory.

use std::path::PathBuf;
use std::sync::OnceLock;

use etcetera::app_strategy::{self, AppStrategy, AppStrategyArgs};

#[cfg(windows)]
type NativeStrategy = app_strategy::Windows;
#[cfg(any(target_os = "macos", target_os = "ios"))]
type NativeStrategy = app_strategy::Apple;
#[cfg(not(any(windows, target_os = "macos", target_os = "ios")))]
type NativeStrategy = app_strategy::Xdg;

fn strategy() -> &'static NativeStrategy {
    static STRATEGY: OnceLock<NativeStrategy> = OnceLock::new();
    STRATEGY.get_or_init(|| {
        app_strategy::choose_native_strategy(AppStrategyArgs {
            top_level_domain: "com".to_string(),
            author: "rodrigo".to_string(),
            app_name: "chess-browser".to_string(),
        })
        .expect("Could not determine home directory")
    })
}

/// The app's configuration directory (per-OS convention, named by the
/// strategy).
pub fn config_dir() -> PathBuf {
    strategy().config_dir()
}

/// The app's data directory (per-OS convention, named by the strategy).
pub fn data_dir() -> PathBuf {
    strategy().data_dir()
}

/// Path of the user's `config.toml` inside the configuration directory.
pub fn config_path() -> PathBuf {
    strategy().in_config_dir("config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_path_lives_in_config_dir() {
        assert_eq!(config_path().parent(), Some(config_dir().as_path()));
        assert_eq!(config_path().file_name(), Some(std::ffi::OsStr::new("config.toml")));
    }

    #[test]
    fn data_dir_is_named_by_the_strategy() {
        // Windows appends a `data` subfolder and uses `{author}/{app_name}`;
        // Apple names the folder by bundle id; XDG uses the unixy app name.
        let names = [
            std::ffi::OsStr::new("chess-browser"),
            std::ffi::OsStr::new("com.rodrigo.chess-browser"),
        ];
        assert!(data_dir()
            .components()
            .any(|c| names.contains(&c.as_os_str())));
    }
}
