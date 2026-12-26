//! Tauri commands over [`chess_browser_core::config`]: the configuration
//! model, defaults, migration and load/save lifecycle live in core; this
//! module only adapts them to IPC and serves bundled assets.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use tauri_specta::Event;
use chess_browser_core::config::{self, ConfigPatch, StyleCatalog};

use crate::dto::ConfigStartupResult;
use crate::error::{io_error_code, CommandError};

#[tauri::command]
#[specta::specta]
pub fn get_config_startup() -> ConfigStartupResult {
    let result = config::load_config_from_path(&config::config_path(), true);
    ConfigStartupResult {
        diagnostics: config::config_diagnostics(&result.config),
        config: result.config,
        status: result.status,
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_config_directory() -> String {
    config::config_path()
        .parent()
        .expect("config path has a parent")
        .to_string_lossy()
        .into_owned()
}

fn image_mime_type(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn resolve_asset_path(config_file: &Path, configured: &Path) -> PathBuf {
    if configured.is_absolute() {
        configured.to_path_buf()
    } else {
        config_file
            .parent()
            .expect("config path has a parent")
            .join(configured)
    }
}

#[tauri::command]
#[specta::specta]
pub fn resolve_config_asset(path: String) -> Result<String, CommandError> {
    let configured = Path::new(&path);
    let candidate = resolve_asset_path(&config::config_path(), configured);
    let resolved = candidate.canonicalize().map_err(|error| {
        CommandError::new(
            io_error_code(error.kind()),
            format!(
                "could not resolve '{}' to '{}': {}",
                path,
                candidate.display(),
                error
            ),
        )
    })?;
    if !resolved.is_file() {
        return Err(CommandError::new(
            "error",
            format!(
                "resolved path '{}' is not a regular file",
                resolved.display()
            ),
        ));
    }
    let mime = image_mime_type(&resolved).ok_or_else(|| {
        CommandError::new(
            "error",
            format!("unsupported image type for '{}'", resolved.display()),
        )
    })?;
    let bytes = fs::read(&resolved).map_err(|error| {
        CommandError::new(
            io_error_code(error.kind()),
            format!("could not read '{}': {}", resolved.display(), error),
        )
    })?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

#[tauri::command]
#[specta::specta]
pub fn get_style_catalog() -> StyleCatalog {
    config::style_catalog()
}

#[tauri::command]
#[specta::specta]
pub fn save_config(patch: ConfigPatch, app: tauri::AppHandle) -> Result<(), CommandError> {
    // The patch is applied on top of the config as currently on disk, so a
    // save never resurrects state from a stale frontend snapshot.
    let mut config = chess_browser_core::config::load_config();
    config::apply_patch(&mut config, &patch);
    // Core config APIs return `String` errors; `From<String>` keeps their
    // display text intact while wrapping them in the shared contract.
    config::validate_style_structure(&config)?;
    config::write_config_file(&config)?;
    // Listeners (every window) mutate only the changed keys; the saving
    // window already holds these values and skips the equal patch.
    let _ = crate::events::ConfigChanged(patch).emit(&app);
    Ok(())
}

/// The built-in keybindings. The loaded config already has them merged in,
/// so the shortcut editor needs them separately to mark customized
/// actions and to reset them.
#[tauri::command]
#[specta::specta]
pub fn get_default_keybindings() -> HashMap<String, Vec<String>> {
    config::default_keybindings()
}

#[tauri::command]
#[specta::specta]
pub fn save_keybindings(
    keybindings: HashMap<String, Vec<String>>,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    config::write_keybindings_preserving_comments(&config::config_path(), keybindings.clone())?;
    let _ = crate::events::ConfigChanged(ConfigPatch {
        keybindings: Some(keybindings),
        ..ConfigPatch::default()
    })
    .emit(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_asset_paths_resolve_from_config_directory() {
        let config = Path::new("/home/user/.config/chess_browser/config.toml");
        let resolved = resolve_asset_path(config, Path::new("../../Pictures/chess/board.png"));
        assert_eq!(
            resolved,
            Path::new("/home/user/.config/chess_browser/../../Pictures/chess/board.png")
        );
    }

    #[test]
    fn image_mime_type_accepts_supported_extensions() {
        assert_eq!(image_mime_type(Path::new("board.PNG")), Some("image/png"));
        assert_eq!(
            image_mime_type(Path::new("board.svg")),
            Some("image/svg+xml")
        );
        assert_eq!(image_mime_type(Path::new("board.bmp")), None);
    }
}
