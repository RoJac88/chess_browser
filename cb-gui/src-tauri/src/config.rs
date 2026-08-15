use std::fs;
use std::path::PathBuf;

use crate::dto::{Config, ExplorerSortConfig};

const DEFAULT_MAX_DEPTH: u32 = 18;
const DEFAULT_WRITE_EVAL_POLICY: &str = "never";
const VALID_WRITE_EVAL_POLICIES: [&str; 3] = ["overwrite", "write_missing", "never"];
const DEFAULT_EXPLORER_SORT_BY: &str = "type";
const DEFAULT_EXPLORER_SORT_DIRECTION: &str = "asc";
const VALID_EXPLORER_SORT_BY: [&str; 3] = ["name", "type", "size"];
const VALID_EXPLORER_SORT_DIRECTION: [&str; 2] = ["asc", "desc"];

fn config_path() -> PathBuf {
    dirs::config_dir()
        .expect("Could not determine config directory")
        .join("chess_browser")
        .join("config.toml")
}

fn sanitize_config(config: &mut Config) -> bool {
    let mut changed = false;
    if config.max_depth.map_or(true, |depth| depth < 1) {
        config.max_depth = Some(DEFAULT_MAX_DEPTH);
        changed = true;
    }
    let policy_is_valid = config
        .write_eval_policy
        .as_deref()
        .map_or(false, |policy| VALID_WRITE_EVAL_POLICIES.contains(&policy));
    if !policy_is_valid {
        config.write_eval_policy = Some(DEFAULT_WRITE_EVAL_POLICY.into());
        changed = true;
    }
    let sort_is_valid = config.explorer_sort.as_ref().is_some_and(|sort| {
        VALID_EXPLORER_SORT_BY.contains(&sort.sort_by.as_str())
            && VALID_EXPLORER_SORT_DIRECTION.contains(&sort.direction.as_str())
    });
    if !sort_is_valid {
        config.explorer_sort = Some(ExplorerSortConfig {
            sort_by: DEFAULT_EXPLORER_SORT_BY.into(),
            direction: DEFAULT_EXPLORER_SORT_DIRECTION.into(),
        });
        changed = true;
    }
    changed
}

fn load_config() -> Config {
    let path = config_path();
    let mut config = fs::read_to_string(&path)
        .ok()
        .and_then(|content| toml::from_str(&content).ok())
        .unwrap_or_else(default_config);
    if sanitize_config(&mut config) {
        let _ = write_config_file(&config);
    }
    config
}

fn default_config() -> Config {
    Config {
        favorites: vec![],
        default_directory: None,
        max_history: Some(100),
        board_animation_duration: Some(150),
        font_size: Some(0.95),
        icon_size: None,
        columns: None,
        theme_mode: Some("system".into()),
        light_theme: None,
        dark_theme: None,
        themes: None,
        engines: None,
        max_depth: Some(DEFAULT_MAX_DEPTH),
        write_eval_policy: Some(DEFAULT_WRITE_EVAL_POLICY.into()),
        explorer_sort: Some(ExplorerSortConfig {
            sort_by: DEFAULT_EXPLORER_SORT_BY.into(),
            direction: DEFAULT_EXPLORER_SORT_DIRECTION.into(),
        }),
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
            font_size: Some(0.95),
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
            max_depth: Some(18),
            write_eval_policy: Some("never".into()),
            explorer_sort: None,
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
        assert!(toml_str.contains("maxDepth = 18"));
        assert!(toml_str.contains("writeEvalPolicy = \"never\""));

        let parsed: Config = toml::from_str(&toml_str).expect("parse config");
        assert_eq!(parsed.max_depth, Some(18));
        assert_eq!(parsed.write_eval_policy.as_deref(), Some("never"));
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

    #[test]
    fn config_defaults_max_depth_to_18() {
        let config = default_config();
        assert_eq!(config.max_depth, Some(18));
    }

    #[test]
    fn config_defaults_write_eval_policy_to_never() {
        let config = default_config();
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    #[test]
    fn sanitize_config_defaults_missing_max_depth() {
        let mut config = Config { max_depth: None, ..Default::default() };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.max_depth, Some(DEFAULT_MAX_DEPTH));
    }

    #[test]
    fn sanitize_config_defaults_invalid_max_depth() {
        let mut config = Config { max_depth: Some(0), ..Default::default() };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.max_depth, Some(DEFAULT_MAX_DEPTH));
    }

    #[test]
    fn sanitize_config_keeps_valid_max_depth() {
        let mut config = Config {
            max_depth: Some(22),
            write_eval_policy: Some("never".into()),
            explorer_sort: Some(ExplorerSortConfig {
                sort_by: "type".into(),
                direction: "asc".into(),
            }),
            ..Default::default()
        };
        assert!(!sanitize_config(&mut config));
        assert_eq!(config.max_depth, Some(22));
    }

    #[test]
    fn sanitize_config_defaults_missing_policy() {
        let mut config = Config { write_eval_policy: None, ..Default::default() };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    #[test]
    fn sanitize_config_defaults_invalid_policy() {
        let mut config =
            Config { write_eval_policy: Some("sometimes".into()), ..Default::default() };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    #[test]
    fn sanitize_config_keeps_valid_policy() {
        let mut config = Config {
            max_depth: Some(22),
            write_eval_policy: Some("overwrite".into()),
            explorer_sort: Some(ExplorerSortConfig {
                sort_by: "type".into(),
                direction: "asc".into(),
            }),
            ..Default::default()
        };
        assert!(!sanitize_config(&mut config));
        assert_eq!(config.write_eval_policy.as_deref(), Some("overwrite"));
    }
}
