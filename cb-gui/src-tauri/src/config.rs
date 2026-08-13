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
    Config {
        favorites: vec![],
        default_directory: None,
        max_history: Some(100),
        board_animation_duration: Some(150),
        font_size: Some(0.9),
        icon_size: None,
        columns: None,
        theme_mode: Some("system".into()),
        light_theme: None,
        dark_theme: None,
        themes: None,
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