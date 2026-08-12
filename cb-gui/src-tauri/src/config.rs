use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::dto::Config;

fn config_path() -> PathBuf {
    dirs::config_dir()
        .expect("Could not determine config directory")
        .join("chess_browser")
        .join("config.toml")
}

fn load_config() -> Config {
    let path = config_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|content| toml::from_str(&content).ok())
        .unwrap_or_else(default_config)
}

fn default_config() -> Config {
    let mut themes = HashMap::new();
    let mut default_theme = HashMap::new();

    default_theme.insert("color_bg_primary".into(), "#1a1a2e".into());
    default_theme.insert("color_bg_secondary".into(), "#16213e".into());
    default_theme.insert("color_bg_surface".into(), "#1f2b47".into());
    default_theme.insert("color_bg_hover".into(), "#2a3a5c".into());
    default_theme.insert("color_bg_selected".into(), "#0d7377".into());
    default_theme.insert("color_bg_error".into(), "#4a0e0e".into());
    default_theme.insert("color_text_primary".into(), "#e0e0e0".into());
    default_theme.insert("color_text_secondary".into(), "#a0a0a0".into());
    default_theme.insert("color_text_muted".into(), "#b0b0b0".into());
    default_theme.insert("color_text_error".into(), "#ff6b6b".into());
    default_theme.insert("color_accent".into(), "#e94560".into());
    default_theme.insert("color_accent_hover".into(), "#ff6b81".into());
    default_theme.insert("color_accent_focus".into(), "rgba(233, 69, 96, 0.25)".into());
    default_theme.insert("color_accent_soft".into(), "rgba(233, 69, 96, 0.15)".into());
    default_theme.insert("color_text_accent".into(), "#ff6b81".into());
    default_theme.insert("color_success".into(), "#4caf50".into());
    default_theme.insert("color_text_on_accent".into(), "#ffffff".into());
    default_theme.insert("color_bg_warning".into(), "#4a3a00".into());
    default_theme.insert("color_text_warning".into(), "#ffcf40".into());
    default_theme.insert("color_bg_info".into(), "#0d2a3d".into());
    default_theme.insert("color_text_info".into(), "#64b5f6".into());
    default_theme.insert("color_bg_success".into(), "#0d3312".into());
    default_theme.insert("color_text_success".into(), "#8bc34a".into());
    default_theme.insert("color_icon_database".into(), "#ffd700".into());
    default_theme.insert("color_icon_directory".into(), "#64b5f6".into());
    default_theme.insert("color_icon_pgn".into(), "#a8d8a8".into());
    default_theme.insert("color_nag_badge".into(), "#b8860b".into());
    default_theme.insert("color_nag_badge_hover".into(), "#d4a017".into());
    default_theme.insert("color_border".into(), "#2a2a4a".into());
    default_theme.insert("color_separator".into(), "#3a3a5a".into());
    default_theme.insert("color_up_button_bg".into(), "#3a3a5a".into());
    default_theme.insert("color_up_button_disabled".into(), "#2a2a3a".into());
    default_theme.insert("color_up_button_hover".into(), "#4a4a6a".into());
    default_theme.insert("color_up_button_text".into(), "#e0e0e0".into());
    default_theme.insert("color_result_win_w".into(), "#4a9eff".into());
    default_theme.insert("color_result_win_b".into(), "#ff4a4a".into());
    default_theme.insert("color_result_draw".into(), "#888888".into());
    default_theme.insert("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into());
    default_theme.insert("color_danger_bg".into(), "#6b1a1a".into());
    default_theme.insert("color_warning_border".into(), "#e0a800".into());
    default_theme.insert("color_selected_bg".into(), "rgba(13, 115, 119, 0.25)".into());
    default_theme.insert("color_selected_text".into(), "#4dd0c8".into());
    default_theme.insert("color_black".into(), "#000000".into());
    default_theme.insert("shadow_sm".into(), "0 4px 12px rgba(0, 0, 0, 0.4)".into());
    default_theme.insert("shadow_md".into(), "0 8px 24px rgba(0, 0, 0, 0.5)".into());
    default_theme.insert("shadow_lg".into(), "0 8px 32px rgba(0, 0, 0, 0.5)".into());
    default_theme.insert("shadow_dropdown".into(), "0 6px 20px rgba(0, 0, 0, 0.55)".into());
    default_theme.insert("font_family".into(), "'Segoe UI', system-ui, -apple-system, sans-serif".into());
    default_theme.insert("font_size_2xs".into(), "0.7rem".into());
    default_theme.insert("font_size_xs".into(), "0.75rem".into());
    default_theme.insert("font_size_sm".into(), "0.8rem".into());
    default_theme.insert("font_size_lg".into(), "1rem".into());
    default_theme.insert("spacing_2xs".into(), "6px".into());
    default_theme.insert("spacing_xs".into(), "4px".into());
    default_theme.insert("spacing_sm".into(), "8px".into());
    default_theme.insert("spacing_md".into(), "12px".into());
    default_theme.insert("spacing_lg".into(), "16px".into());
    default_theme.insert("spacing_xl".into(), "24px".into());
    default_theme.insert("border_radius".into(), "4px".into());
    default_theme.insert("border_radius_lg".into(), "8px".into());

    themes.insert("default".into(), default_theme);

    Config {
        favorites: vec![],
        default_directory: None,
        max_history: Some(100),
        board_animation_duration: Some(150),
        font_size: Some(0.9),
        icon_size: None,
        columns: None,
        theme: Some("default".into()),
        themes: Some(themes),
    }
}

fn write_config_file(config: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {}", e))?;
    }
    let content =
        toml::to_string(config).map_err(|e| format!("Failed to serialize config: {}", e))?;
    fs::write(&path, content).map_err(|e| format!("Failed to write config: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn get_config() -> Config {
    load_config()
}

#[tauri::command]
pub fn save_config(config: Config) -> Result<(), String> {
    write_config_file(&config)
}