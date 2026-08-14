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
        engines: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{EngineConfig, EngineSettings};
    use std::collections::HashMap;

    fn sample_config() -> Config {
        let mut advanced = HashMap::new();
        advanced.insert("Skill Level".to_string(), serde_json::json!(5));
        advanced.insert("UCI_ShowWDL".to_string(), serde_json::json!(true));
        advanced.insert("SyzygyPath".to_string(), serde_json::json!("/root/syzygy"));
        Config {
            favorites: vec!["/home/chess".into()],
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
            engines: Some(vec![EngineConfig {
                name: "Stockfish 18".into(),
                path: "/usr/bin/stockfish".into(),
                settings: EngineSettings {
                    threads: 4,
                    hash: 128,
                    multi_pv: 1,
                    move_overhead: 10,
                    ponder: false,
                    own_book: true,
                    limit_strength: false,
                },
                advanced,
            }]),
        }
    }

    #[test]
    fn config_toml_round_trips_engines_and_advanced() {
        let config = sample_config();
        let toml_str = toml::to_string(&config).expect("serialize config");
        assert!(toml_str.contains("[[engines]]"));
        assert!(toml_str.contains("name = \"Stockfish 18\""));
        assert!(toml_str.contains("multiPv = 1"));
        assert!(toml_str.contains("moveOverhead = 10"));
        assert!(toml_str.contains("ownBook = true"));
        assert!(toml_str.contains("[engines.advanced]"));
        assert!(toml_str.contains("\"Skill Level\" = 5"));
        assert!(toml_str.contains("UCI_ShowWDL = true"));
        assert!(toml_str.contains("SyzygyPath = \"/root/syzygy\""));

        let parsed: Config = toml::from_str(&toml_str).expect("parse config");
        let engines = parsed.engines.expect("engines present");
        assert_eq!(engines.len(), 1);
        let engine = &engines[0];
        assert_eq!(engine.name, "Stockfish 18");
        assert_eq!(engine.path, "/usr/bin/stockfish");
        assert_eq!(engine.settings.threads, 4);
        assert_eq!(engine.settings.hash, 128);
        assert_eq!(engine.settings.multi_pv, 1);
        assert_eq!(engine.settings.move_overhead, 10);
        assert!(!engine.settings.ponder);
        assert!(engine.settings.own_book);
        assert!(!engine.settings.limit_strength);
        assert_eq!(engine.advanced["Skill Level"], 5);
        assert_eq!(engine.advanced["UCI_ShowWDL"], true);
        assert_eq!(engine.advanced["SyzygyPath"], "/root/syzygy");
    }

    #[test]
    fn config_toml_preserves_engine_order() {
        let make = |name: &str| EngineConfig {
            name: name.into(),
            path: format!("/usr/bin/{name}"),
            settings: EngineSettings {
                threads: 4,
                hash: 128,
                multi_pv: 1,
                move_overhead: 10,
                ponder: false,
                own_book: true,
                limit_strength: false,
            },
            advanced: HashMap::new(),
        };
        let order = vec![make("c"), make("a"), make("b")];
        let config = Config { engines: Some(order), ..Default::default() };
        let toml_str = toml::to_string(&config).expect("serialize config");

        let parsed: Config = toml::from_str(&toml_str).expect("parse config");
        let engines = parsed.engines.expect("engines present");
        let names: Vec<_> = engines.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["c", "a", "b"]);
    }

    #[test]
    fn config_toml_omits_advanced_table_when_empty() {
        let mut config = sample_config();
        config.engines.as_mut().unwrap()[0].advanced.clear();
        let toml_str = toml::to_string(&config).expect("serialize config");
        assert!(!toml_str.contains("advanced"));
    }

    #[test]
    fn config_toml_omits_engines_when_none() {
        let config = Config { engines: None, ..Default::default() };
        let toml_str = toml::to_string(&config).expect("serialize config");
        assert!(!toml_str.contains("engines"));
    }
}