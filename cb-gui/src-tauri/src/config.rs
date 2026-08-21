use std::fs;
use std::path::{Path, PathBuf};

use crate::dto::{
    default_keybindings, Config, ConfigDiagnostic, ConfigFile, ConfigLoadResult, ConfigLoadStatus,
    StyleCatalog,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::collections::HashMap;
use tauri::Emitter;

const VALID_WRITE_EVAL_POLICIES: [&str; 3] = ["overwrite", "write_missing", "never"];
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
    let defaults = Config::default();
    if config.max_depth.map_or(true, |depth| depth < 1) {
        config.max_depth = defaults.max_depth;
        changed = true;
    }
    let policy_is_valid = config
        .write_eval_policy
        .as_deref()
        .map_or(false, |policy| VALID_WRITE_EVAL_POLICIES.contains(&policy));
    if !policy_is_valid {
        config.write_eval_policy = defaults.write_eval_policy;
        changed = true;
    }
    let sort_is_valid = config.explorer_sort.as_ref().is_some_and(|sort| {
        VALID_EXPLORER_SORT_BY.contains(&sort.sort_by.as_str())
            && VALID_EXPLORER_SORT_DIRECTION.contains(&sort.direction.as_str())
    });
    if !sort_is_valid {
        config.explorer_sort = defaults.explorer_sort;
        changed = true;
    }
    changed
}

const LEGACY_KEYS: [&str; 20] = [
    "defaultDirectory",
    "maxHistory",
    "fontSize",
    "iconSize",
    "themeMode",
    "lightTheme",
    "darkTheme",
    "pieceSet",
    "boardStyle",
    "pieceSets",
    "maxDepth",
    "writeEvalPolicy",
    "explorerSort",
    "backgroundSize",
    "multiPv",
    "moveOverhead",
    "ownBook",
    "limitStrength",
    "sortBy",
    "boardAnimationDuration",
];

fn contains_legacy_key(value: &toml::Value) -> bool {
    match value {
        toml::Value::Table(table) => table
            .iter()
            .any(|(key, value)| LEGACY_KEYS.contains(&key.as_str()) || contains_legacy_key(value)),
        toml::Value::Array(values) => values.iter().any(contains_legacy_key),
        _ => false,
    }
}

fn parse_config(content: &str) -> Result<(Config, bool, bool), toml::de::Error> {
    let value = toml::from_str::<toml::Value>(content)?;
    if contains_legacy_key(&value) {
        let mut config = toml::from_str::<Config>(content)?;
        let keybindings_changed = merge_default_keybindings(&mut config);
        Ok((config, true, keybindings_changed))
    } else {
        let mut config: Config = toml::from_str::<ConfigFile>(content)?.into();
        let keybindings_changed = merge_default_keybindings(&mut config);
        Ok((config, false, keybindings_changed))
    }
}

fn merge_default_keybindings(config: &mut Config) -> bool {
    let mut changed = false;
    for (action, bindings) in default_keybindings() {
        if let std::collections::hash_map::Entry::Vacant(entry) = config.keybindings.entry(action) {
            entry.insert(bindings);
            changed = true;
        }
    }
    for (action, old_bindings, new_bindings) in STALE_KEYBINDING_DEFAULT_UPGRADES {
        if let Some(bindings) = config.keybindings.get_mut(*action) {
            let is_old_default = bindings
                .iter()
                .map(String::as_str)
                .eq(old_bindings.iter().copied());
            if is_old_default {
                *bindings = new_bindings
                    .iter()
                    .map(|binding| (*binding).into())
                    .collect();
                changed = true;
            }
        }
    }
    changed
}

// Upgrade defaults without overwriting user-customized bindings.
const STALE_KEYBINDING_DEFAULT_UPGRADES: &[(&str, &[&str], &[&str])] = &[
    ("explorer.select-next", &["ArrowDown"], &["ArrowDown", "J"]),
    ("explorer.select-previous", &["ArrowUp"], &["ArrowUp", "K"]),
];

fn load_config_from_path(path: &Path, announce: bool) -> ConfigLoadResult {
    let path_display = path.to_string_lossy().into_owned();
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            match write_config_file_at(path, &config) {
                Ok(()) => {
                    if announce {
                        println!("Generated new config file: {path_display}");
                    }
                    return ConfigLoadResult {
                        config,
                        status: ConfigLoadStatus {
                            kind: "created".into(),
                            path: path_display,
                            message: None,
                        },
                    };
                }
                Err(write_error) => {
                    if announce {
                        eprintln!("Failed to generate config file '{path_display}': {write_error}");
                        println!(
                            "Config file could not be generated; using defaults: {path_display}"
                        );
                    }
                    return ConfigLoadResult {
                        config,
                        status: ConfigLoadStatus {
                            kind: "error".into(),
                            path: path_display,
                            message: Some(write_error),
                        },
                    };
                }
            }
        }
        Err(error) => {
            let message = format!("failed to read config file '{path_display}': {error}");
            if announce {
                eprintln!("{message}");
                println!("Config file could not be loaded; using defaults: {path_display}");
            }
            return ConfigLoadResult {
                config: Config::default(),
                status: ConfigLoadStatus {
                    kind: "invalid".into(),
                    path: path_display,
                    message: Some(message),
                },
            };
        }
    };

    if announce {
        println!("Found config file: {path_display}");
    }
    let (mut config, migrated, keybindings_changed) = match parse_config(&content) {
        Ok(parsed) => parsed,
        Err(error) => {
            let message = format!("invalid config file '{path_display}': {error}");
            if announce {
                eprintln!("{message}");
                println!("Config file is invalid; using defaults: {path_display}");
            }
            return ConfigLoadResult {
                config: Config::default(),
                status: ConfigLoadStatus {
                    kind: "invalid".into(),
                    path: path_display,
                    message: Some(message),
                },
            };
        }
    };

    let sanitized = sanitize_config(&mut config);
    let status = if migrated || keybindings_changed || sanitized {
        match write_config_file_at(path, &config) {
            Ok(()) => {
                if announce {
                    println!("Updated config file: {path_display}");
                }
                ConfigLoadStatus {
                    kind: "updated".into(),
                    path: path_display,
                    message: None,
                }
            }
            Err(error) => {
                let message = format!("failed to update config file '{path_display}': {error}");
                if announce {
                    eprintln!("{message}");
                }
                ConfigLoadStatus {
                    kind: "error".into(),
                    path: path_display,
                    message: Some(message),
                }
            }
        }
    } else {
        ConfigLoadStatus {
            kind: "found".into(),
            path: path_display,
            message: None,
        }
    };

    ConfigLoadResult { config, status }
}

fn load_config() -> Config {
    load_config_from_path(&config_path(), false).config
}

pub fn style_catalog() -> StyleCatalog {
    StyleCatalog {
        // These are the complete board and piece assets shipped with the app.
        piece_sets: vec![
            "cburnett".into(),
            "alpha".into(),
            "chessbase".into(),
            "companion".into(),
            "fresca".into(),
            "merida".into(),
        ],
        board_styles: vec![
            "brown".into(),
            "blue-marble".into(),
            "green-plastic".into(),
            "maple".into(),
            "metal".into(),
            "wood".into(),
        ],
    }
}

pub fn config_diagnostics(config: &Config) -> Vec<ConfigDiagnostic> {
    let mut diagnostics = Vec::new();
    if let Some(name) = config.piece_set.as_deref() {
        if !config
            .piece_sets
            .as_ref()
            .is_some_and(|sets| sets.contains_key(name))
        {
            diagnostics.push(ConfigDiagnostic {
                category: "pieceSet".into(),
                name: Some(name.into()),
                key: None,
                message: "Piece set is not defined; using cburnett.".into(),
            });
        }
    }
    if let Some(name) = config.board_style.as_deref() {
        if !config
            .boards
            .as_ref()
            .is_some_and(|boards| boards.contains_key(name))
        {
            diagnostics.push(ConfigDiagnostic {
                category: "boardStyle".into(),
                name: Some(name.into()),
                key: None,
                message: "Board style is not defined; using brown.".into(),
            });
        }
    }
    diagnostics
}

fn validate_style_structure(config: &Config) -> Result<(), String> {
    if let Some(sets) = &config.piece_sets {
        for (name, set) in sets {
            if set.builtin.is_none()
                && [
                    &set.wp, &set.wn, &set.wb, &set.wr, &set.wq, &set.wk, &set.bp, &set.bn,
                    &set.bb, &set.br, &set.bq, &set.bk,
                ]
                .iter()
                .any(|asset| asset.is_none())
            {
                return Err(format!(
                    "Piece set '{name}' must define all 12 piece assets"
                ));
            }
        }
    }
    if let Some(boards) = &config.boards {
        for (name, board) in boards {
            if board.builtin.is_none()
                && board.background.is_none()
                && (board.light.is_none() || board.dark.is_none())
            {
                return Err(format!(
                    "Board style '{name}' must define a background or both light and dark values"
                ));
            }
            if board.squares.keys().any(|square| {
                square.len() != 2
                    || !square.as_bytes()[0].is_ascii_lowercase()
                    || !(b'1'..=b'8').contains(&square.as_bytes()[1])
            }) {
                return Err(format!(
                    "Board style '{name}' contains an invalid square key"
                ));
            }
        }
    }
    Ok(())
}

fn write_config_file(config: &Config) -> Result<(), String> {
    write_config_file_at(&config_path(), config)
}

fn write_config_file_at(path: &Path, config: &Config) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {}", e))?;
    }
    let content = toml::to_string(&ConfigFile::from(config))
        .map_err(|e| format!("Failed to serialize config: {}", e))?;
    fs::write(&path, content).map_err(|e| format!("Failed to write config: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn get_config() -> Config {
    load_config()
}

#[tauri::command]
pub fn get_config_startup() -> ConfigLoadResult {
    load_config_from_path(&config_path(), true)
}

#[tauri::command]
pub fn get_config_directory() -> String {
    config_path()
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
pub fn resolve_config_asset(path: String) -> Result<String, String> {
    let configured = Path::new(&path);
    let candidate = resolve_asset_path(&config_path(), configured);
    let resolved = candidate.canonicalize().map_err(|error| {
        format!(
            "could not resolve '{}' to '{}': {}",
            path,
            candidate.display(),
            error
        )
    })?;
    if !resolved.is_file() {
        return Err(format!(
            "resolved path '{}' is not a regular file",
            resolved.display()
        ));
    }
    let mime = image_mime_type(&resolved)
        .ok_or_else(|| format!("unsupported image type for '{}'", resolved.display()))?;
    let bytes = fs::read(&resolved)
        .map_err(|error| format!("could not read '{}': {}", resolved.display(), error))?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

#[tauri::command]
pub fn get_style_catalog() -> StyleCatalog {
    style_catalog()
}

#[tauri::command]
pub fn get_config_diagnostics() -> Vec<ConfigDiagnostic> {
    let path = config_path();
    let Some(content) = fs::read_to_string(path).ok() else {
        return Vec::new();
    };
    match parse_config(&content) {
        Ok((config, _, _)) => config_diagnostics(&config),
        Err(error) => vec![ConfigDiagnostic {
            category: "parse".into(),
            name: None,
            key: None,
            message: format!("config.toml could not be parsed: {error}; using defaults."),
        }],
    }
}

#[tauri::command]
pub fn save_config(config: Config, app: tauri::AppHandle) -> Result<(), String> {
    validate_style_structure(&config)?;
    write_config_file(&config)?;
    let _ = app.emit("config-changed", ());
    Ok(())
}

#[tauri::command]
pub fn save_keybindings(
    keybindings: HashMap<String, Vec<String>>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }

    let content = fs::read_to_string(&path).unwrap_or_default();
    let mut document = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("Failed to parse config: {e}"))?;
    let mut table = toml_edit::Table::new();
    for (action, bindings) in keybindings {
        let mut values = toml_edit::Array::new();
        for binding in bindings {
            values.push(binding);
        }
        table.insert(
            &action,
            toml_edit::Item::Value(toml_edit::Value::Array(values)),
        );
    }
    document["keybindings"] = toml_edit::Item::Table(table);
    fs::write(&path, document.to_string()).map_err(|e| format!("Failed to write config: {e}"))?;
    let _ = app.emit("config-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{
        BoardStyleConfig, EngineConfig, EngineSettings, ExplorerSortConfig, PieceSetConfig,
    };
    use std::collections::HashMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_config_path(label: &str) -> std::path::PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "cb-gui-config-{label}-{}-{suffix}.toml",
            std::process::id()
        ))
    }

    fn sample_config() -> Config {
        let mut advanced = HashMap::new();
        advanced.insert("Skill Level".to_string(), serde_json::json!(5));
        advanced.insert("UCI_ShowWDL".to_string(), serde_json::json!(true));
        advanced.insert("SyzygyPath".to_string(), serde_json::json!("/root/syzygy"));
        Config {
            favorites: vec!["/home/chess".into()],
            default_directory: None,
            max_history: Some(100),
            font_size: Some(0.95),
            icon_size: None,
            columns: None,
            theme_mode: Some("system".into()),
            light_theme: None,
            dark_theme: None,
            themes: None,
            piece_set: Some("cburnett".into()),
            board_style: Some("brown".into()),
            piece_sets: None,
            boards: None,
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
            game_viewer: None,
            board_behavior: None,
            board_animation_duration: Some(150),
            keybindings: HashMap::from([("game.save".into(), vec!["Primary+S".into()])]),
        }
    }

    #[test]
    fn config_toml_round_trips_engines_and_advanced() {
        let config = sample_config();
        let toml_str = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert!(toml_str.contains("[[engines]]"));
        assert!(toml_str.contains("name = \"Stockfish 18\""));
        assert!(toml_str.contains("multi_pv = 1"));
        assert!(toml_str.contains("move_overhead = 10"));
        assert!(toml_str.contains("own_book = true"));
        assert!(toml_str.contains("[engines.advanced]"));
        assert!(toml_str.contains("\"Skill Level\" = 5"));
        assert!(toml_str.contains("UCI_ShowWDL = true"));
        assert!(toml_str.contains("SyzygyPath = \"/root/syzygy\""));
        assert!(toml_str.contains("max_depth = 18"));
        assert!(toml_str.contains("write_eval_policy = \"never\""));

        let parsed: Config = toml::from_str::<ConfigFile>(&toml_str)
            .expect("parse config")
            .into();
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
        let config = Config {
            engines: Some(order),
            ..Default::default()
        };
        let toml_str = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");

        let parsed: Config = toml::from_str::<ConfigFile>(&toml_str)
            .expect("parse config")
            .into();
        let engines = parsed.engines.expect("engines present");
        let names: Vec<_> = engines.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["c", "a", "b"]);
    }

    #[test]
    fn config_toml_omits_advanced_table_when_empty() {
        let mut config = sample_config();
        config.engines.as_mut().unwrap()[0].advanced.clear();
        let toml_str = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert!(!toml_str.contains("advanced"));
    }

    #[test]
    fn config_toml_omits_engines_when_none() {
        let config = Config {
            engines: None,
            ..Default::default()
        };
        let toml_str = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert!(!toml_str.contains("engines"));
    }

    #[test]
    fn config_toml_round_trips_custom_board_and_piece_styles() {
        let mut piece_sets = HashMap::new();
        piece_sets.insert(
            "custom".into(),
            PieceSetConfig {
                wn: Some("url('data:image/png;base64,abc')".into()),
                bk: Some("pieces/black-king.svg".into()),
                ..Default::default()
            },
        );
        let mut boards = HashMap::new();
        let mut squares = HashMap::new();
        squares.insert("a1".into(), "textures/a1.svg".into());
        boards.insert(
            "custom".into(),
            BoardStyleConfig {
                background: Some("boards/horsey.svg".into()),
                background_size: Some("cover".into()),
                squares,
                ..Default::default()
            },
        );
        let config = Config {
            piece_set: Some("custom".into()),
            board_style: Some("custom".into()),
            piece_sets: Some(piece_sets),
            boards: Some(boards),
            ..Default::default()
        };

        let toml_str = toml::to_string(&ConfigFile::from(&config)).expect("serialize styles");
        assert!(toml_str.contains("[piece_sets.custom]"));
        assert!(toml_str.contains("wn = \"url('data:image/png;base64,abc')\""));
        assert!(toml_str.contains("[boards.custom]"));
        assert!(toml_str.contains("[boards.custom.squares]"));

        let parsed: Config = toml::from_str::<ConfigFile>(&toml_str)
            .expect("parse styles")
            .into();
        assert_eq!(parsed.piece_set.as_deref(), Some("custom"));
        assert_eq!(
            parsed.piece_sets.unwrap()["custom"].wn.as_deref(),
            Some("url('data:image/png;base64,abc')")
        );
        assert_eq!(
            parsed.boards.unwrap()["custom"].squares["a1"],
            "textures/a1.svg"
        );
    }

    #[test]
    fn config_defaults_max_depth_to_18() {
        let config = Config::default();
        assert_eq!(config.max_depth, Some(18));
    }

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

    #[test]
    fn config_defaults_write_eval_policy_to_never() {
        let config = Config::default();
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    #[test]
    fn serde_empty_config_uses_canonical_defaults() {
        let parsed: Config = toml::from_str::<ConfigFile>("")
            .expect("parse empty config")
            .into();
        let defaults = Config::default();
        assert_eq!(parsed.max_history, defaults.max_history);
        assert_eq!(parsed.font_size, defaults.font_size);
        assert_eq!(parsed.piece_set, defaults.piece_set);
        assert_eq!(parsed.game_viewer.as_ref().unwrap().mouse_wheel, "mainline");
        assert_eq!(parsed.board_behavior.as_ref().unwrap().show_dests, true);
        assert_eq!(parsed.keybindings, defaults.keybindings);
    }

    #[test]
    fn missing_config_is_generated_with_all_defaults() {
        let path = test_config_path("created");
        let result = load_config_from_path(&path, false);
        assert_eq!(result.status.kind, "created");
        assert_eq!(result.status.path, path.to_string_lossy());
        let content = fs::read_to_string(&path).expect("generated config");
        assert!(content.contains("[keybindings]"));
        assert!(content.contains("\"game.save\" = [\"Primary+S\"]"));
        assert!(content.contains("[themes.solarized_dark]"));
        assert!(content.contains("color_selection_fg = \"#000000\""));
        assert!(content.contains("[boards.wood]"));
        assert!(content.contains("background = \"/boards/wood.jpg\""));
        assert!(content.contains("[piece_sets.alpha]"));
        assert!(content.contains("wp = \"/piece/alpha/wP.svg\""));
        let generated: Config = toml::from_str::<ConfigFile>(&content)
            .expect("parse generated config")
            .into();
        assert_eq!(generated.keybindings, result.config.keybindings);
        assert_eq!(generated.themes, result.config.themes);
        for name in ["blue-marble", "green-plastic", "maple", "metal", "wood"] {
            assert_eq!(
                generated.boards.as_ref().unwrap()[name].background,
                result.config.boards.as_ref().unwrap()[name].background
            );
        }
        for name in ["alpha", "chessbase", "companion", "fresca", "merida"] {
            assert_eq!(
                generated.piece_sets.as_ref().unwrap()[name].wp,
                result.config.piece_sets.as_ref().unwrap()[name].wp
            );
        }
        let _ = fs::remove_file(path);
    }

    #[test]
    fn default_config_includes_bundled_piece_sets() {
        let piece_sets = Config::default().piece_sets.expect("default piece sets");
        let expected = [
            ("alpha", "svg"),
            ("chessbase", "png"),
            ("companion", "svg"),
            ("fresca", "svg"),
            ("merida", "svg"),
        ];

        for (name, extension) in expected {
            let set = piece_sets.get(name).expect("bundled piece set");
            assert!(set.builtin.is_none());
            assert_eq!(
                set.wp.as_deref(),
                Some(format!("/piece/{name}/wP.{extension}").as_str())
            );
            assert!(set.bk.is_some());
        }
    }

    #[test]
    fn default_config_includes_bundled_board_styles() {
        let boards = Config::default().boards.expect("default boards");
        let expected = [
            ("blue-marble", "/boards/blue-marble.jpg"),
            ("green-plastic", "/boards/green-plastic.png"),
            ("maple", "/boards/maple.jpg"),
            ("metal", "/boards/metal.jpg"),
            ("wood", "/boards/wood.jpg"),
        ];

        for (name, background) in expected {
            let board = boards.get(name).expect("bundled board style");
            assert_eq!(board.background.as_deref(), Some(background));
            assert_eq!(board.background_size.as_deref(), Some("cover"));
            assert!(board.builtin.is_none());
        }
    }

    #[test]
    fn style_catalog_includes_bundled_board_styles() {
        assert_eq!(
            style_catalog().board_styles,
            vec![
                "brown",
                "blue-marble",
                "green-plastic",
                "maple",
                "metal",
                "wood",
            ]
        );
        assert_eq!(
            style_catalog().piece_sets,
            vec![
                "cburnett",
                "alpha",
                "chessbase",
                "companion",
                "fresca",
                "merida"
            ]
        );
    }

    #[test]
    fn default_themes_share_the_schema() {
        let themes = Config::default().themes.expect("default themes");
        assert_eq!(themes.len(), 6);
        assert!(themes.contains_key("claude_light"));
        assert!(themes.contains_key("solarized_light"));
        assert!(themes.contains_key("nord"));
        assert!(themes.contains_key("gruvbox"));
        assert!(themes.contains_key("claude_dark"));
        assert!(themes.contains_key("solarized_dark"));

        let schema = themes
            .values()
            .next()
            .expect("at least one theme")
            .keys()
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(schema.len(), 44);
        for theme in themes.values() {
            assert_eq!(
                theme.keys().collect::<std::collections::HashSet<_>>(),
                schema
            );
            assert!(theme.contains_key("color_selection_fg"));
            assert!(!theme.contains_key("color_selection_text"));
            assert!(!theme.contains_key("color_up_button_bg"));
            assert!(!theme.contains_key("color_up_button_disabled"));
            assert!(!theme.contains_key("color_up_button_hover"));
            assert!(!theme.contains_key("color_up_button_text"));
        }
    }

    #[test]
    fn sanitized_config_is_updated() {
        let path = test_config_path("updated");
        fs::write(&path, "max_depth = 0\n").unwrap();
        let result = load_config_from_path(&path, false);
        assert_eq!(result.status.kind, "updated");
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("max_depth = 18"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn invalid_config_uses_defaults_without_overwriting_file() {
        let path = test_config_path("invalid");
        let original = "max_depth = [not valid toml\n";
        fs::write(&path, original).unwrap();
        let result = load_config_from_path(&path, false);
        assert_eq!(result.status.kind, "invalid");
        assert!(result
            .status
            .message
            .unwrap()
            .contains("invalid config file"));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn partial_keybindings_keep_new_action_defaults_and_allow_empty_overrides() {
        let (mut config, _, _) =
            parse_config("[keybindings]\n\"game.save\" = []\n").expect("parse partial keybindings");
        merge_default_keybindings(&mut config);
        assert!(config.keybindings["game.save"].is_empty());
        assert_eq!(config.keybindings["game.copy"], vec!["Primary+C"]);
        assert_eq!(config.keybindings["engine.toggle"], vec!["L"]);
        assert!(config.keybindings["engine.enable"].is_empty());
        assert!(config.keybindings["engine.disable"].is_empty());
        assert_eq!(
            config.keybindings["engine.increase-lines"],
            vec!["Shift+Plus", "Equals"]
        );
        assert_eq!(config.keybindings["engine.decrease-lines"], vec!["Minus"]);
        assert!(config.keybindings["engine.open-pane"].is_empty());
        assert!(config.keybindings["engine.close-pane"].is_empty());
    }

    #[test]
    fn stale_explorer_keybindings_are_upgraded() {
        let (config, _, keybindings_changed) = parse_config(
            "[keybindings]\n\"explorer.select-next\" = [\"ArrowDown\"]\n\"explorer.select-previous\" = [\"ArrowUp\"]\n",
        )
        .expect("parse stale keybindings");

        assert!(keybindings_changed);
        assert_eq!(
            config.keybindings["explorer.select-next"],
            ["ArrowDown", "J"]
        );
        assert_eq!(
            config.keybindings["explorer.select-previous"],
            ["ArrowUp", "K"]
        );
    }

    #[test]
    fn customized_or_empty_explorer_keybindings_are_preserved() {
        let (mut config, _, _) = parse_config(
            "[keybindings]\n\"explorer.select-next\" = [\"ArrowDown\", \"X\"]\n\"explorer.select-previous\" = []\n",
        )
        .expect("parse customized keybindings");

        merge_default_keybindings(&mut config);
        assert_eq!(
            config.keybindings["explorer.select-next"],
            ["ArrowDown", "X"]
        );
        assert!(config.keybindings["explorer.select-previous"].is_empty());
    }

    #[test]
    fn legacy_config_is_detected_and_converted_to_snake_case() {
        let legacy = r#"
favorites = ["/tmp/chess"]
fontSize = 0.95
pieceSet = "cburnett"
maxDepth = 22

[[engines]]
name = "Stockfish"
path = "/usr/bin/stockfish"

[engines.settings]
threads = 4
hash = 128
multiPv = 2
moveOverhead = 10
ponder = false
ownBook = true
limitStrength = false

[explorerSort]
sortBy = "type"
direction = "asc"
"#;

        let (config, migrated, _) = parse_config(legacy).expect("parse legacy config");
        assert!(migrated);
        assert_eq!(config.font_size, Some(0.95));
        assert_eq!(config.max_depth, Some(22));
        assert_eq!(config.explorer_sort.as_ref().unwrap().sort_by, "type");

        let canonical = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert!(canonical.contains("font_size = 0.95"));
        assert!(canonical.contains("max_depth = 22"));
        assert!(canonical.contains("[explorer_sort]"));
        assert!(canonical.contains("sort_by = \"type\""));
        assert!(!canonical.contains("fontSize"));
        assert!(!canonical.contains("explorerSort"));
    }

    #[test]
    fn sanitize_config_defaults_missing_max_depth() {
        let mut config = Config {
            max_depth: None,
            ..Default::default()
        };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.max_depth, Config::default().max_depth);
    }

    #[test]
    fn sanitize_config_defaults_invalid_max_depth() {
        let mut config = Config {
            max_depth: Some(0),
            ..Default::default()
        };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.max_depth, Config::default().max_depth);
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
        let mut config = Config {
            write_eval_policy: None,
            ..Default::default()
        };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    #[test]
    fn sanitize_config_defaults_invalid_policy() {
        let mut config = Config {
            write_eval_policy: Some("sometimes".into()),
            ..Default::default()
        };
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
