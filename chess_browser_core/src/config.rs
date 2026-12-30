//! Application configuration: the `Config` model shared by every frontend,
//! its TOML representation, defaults (themes, piece sets, keybindings),
//! format migration for legacy camelCase keys, sanitization and the
//! load/save lifecycle.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

fn default_themes() -> HashMap<String, HashMap<String, String>> {
    let mut themes = HashMap::new();
    themes.insert(
        "solarized_dark".into(),
        HashMap::from([
            ("color_accent".into(), "#268BD2".into()),
            (
                "color_accent_focus".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#3F9FE0".into()),
            (
                "color_accent_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#3A1A17".into()),
            ("color_bg_hover".into(), "#0A4552".into()),
            ("color_bg_info".into(), "#0A3A45".into()),
            ("color_bg_primary".into(), "#002B36".into()),
            ("color_bg_secondary".into(), "#073642".into()),
            ("color_bg_success".into(), "#1F3A10".into()),
            ("color_bg_surface".into(), "#073642".into()),
            ("color_bg_warning".into(), "#3A3010".into()),
            ("color_border".into(), "#073642".into()),
            ("color_database".into(), "#B58900".into()),
            ("color_directory".into(), "#268BD2".into()),
            ("color_error".into(), "#DC322F".into()),
            ("color_info".into(), "#2AA198".into()),
            ("color_nag_blunder".into(), "#DC322F".into()),
            ("color_nag_brilliant".into(), "#268BD2".into()),
            ("color_nag_good".into(), "#859900".into()),
            ("color_nag_inaccuracy".into(), "#B58900".into()),
            ("color_nag_interesting".into(), "#2AA198".into()),
            ("color_nag_mistake".into(), "#CB4B16".into()),
            ("color_nag_other".into(), "#586E75".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#859900".into()),
            ("color_result_draw".into(), "#586E75".into()),
            ("color_result_win_b".into(), "#DC322F".into()),
            ("color_result_win_w".into(), "#268BD2".into()),
            ("color_selection_bg".into(), "#268BD2".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#0A4552".into()),
            ("color_success".into(), "#859900".into()),
            ("color_text_comment".into(), "#6E8A93".into()),
            ("color_text_error".into(), "#DC322F".into()),
            ("color_text_info".into(), "#2AA198".into()),
            ("color_text_muted".into(), "#586E75".into()),
            ("color_text_on_accent".into(), "#FDF6E3".into()),
            ("color_text_primary".into(), "#93A1A1".into()),
            ("color_text_secondary".into(), "#839496".into()),
            ("color_text_success".into(), "#859900".into()),
            ("color_text_warning".into(), "#B58900".into()),
            ("color_warning".into(), "#B58900".into()),
            ("scg_brush_blue".into(), "#268BD2".into()),
            ("scg_brush_engine".into(), "#15B5A0".into()),
            ("scg_brush_green".into(), "#7FAF1D".into()),
            ("scg_brush_last_move".into(), "#6C71C4".into()),
            ("scg_brush_red".into(), "#DC322F".into()),
            ("scg_brush_yellow".into(), "#D4A200".into()),
        ]),
    );
    themes.insert(
        "claude_light".into(),
        HashMap::from([
            ("color_accent".into(), "#CC785C".into()),
            (
                "color_accent_focus".into(),
                "rgba(204, 120, 92, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#B96A4F".into()),
            (
                "color_accent_soft".into(),
                "rgba(204, 120, 92, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#F5D5D0".into()),
            ("color_bg_hover".into(), "#ECE9DF".into()),
            ("color_bg_info".into(), "#E8F1FA".into()),
            ("color_bg_primary".into(), "#FAF9F5".into()),
            ("color_bg_secondary".into(), "#F0EEE6".into()),
            ("color_bg_success".into(), "#E8F5E9".into()),
            ("color_bg_surface".into(), "#FFFFFF".into()),
            ("color_bg_warning".into(), "#FFF4D6".into()),
            ("color_border".into(), "#E0DDD3".into()),
            ("color_database".into(), "#D4A017".into()),
            ("color_directory".into(), "#2E7CB8".into()),
            ("color_error".into(), "#C0392B".into()),
            ("color_info".into(), "#2E7CB8".into()),
            ("color_nag_blunder".into(), "#C0392B".into()),
            ("color_nag_brilliant".into(), "#2E7CB8".into()),
            ("color_nag_good".into(), "#4CAF50".into()),
            ("color_nag_inaccuracy".into(), "#D4A017".into()),
            ("color_nag_interesting".into(), "#6FA86F".into()),
            ("color_nag_mistake".into(), "#CC785C".into()),
            ("color_nag_other".into(), "#8E8E89".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.35)".into()),
            ("color_pgn".into(), "#6FA86F".into()),
            ("color_result_draw".into(), "#8E8E89".into()),
            ("color_result_win_b".into(), "#C0392B".into()),
            ("color_result_win_w".into(), "#2E7CB8".into()),
            ("color_selection_bg".into(), "#E4D3C7".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(204, 120, 92, 0.15)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#D8D5CA".into()),
            ("color_success".into(), "#4CAF50".into()),
            ("color_text_comment".into(), "#8A3F68".into()),
            ("color_text_error".into(), "#C0392B".into()),
            ("color_text_info".into(), "#2E7CB8".into()),
            ("color_text_muted".into(), "#8E8E89".into()),
            ("color_text_on_accent".into(), "#FFFFFF".into()),
            ("color_text_primary".into(), "#3D3D3A".into()),
            ("color_text_secondary".into(), "#6B6B67".into()),
            ("color_text_success".into(), "#3E8E41".into()),
            ("color_text_warning".into(), "#A6790A".into()),
            ("color_warning".into(), "#E0A800".into()),
            ("scg_brush_blue".into(), "#3DA0FF".into()),
            ("scg_brush_engine".into(), "#2AC8C0".into()),
            ("scg_brush_green".into(), "#35C04B".into()),
            ("scg_brush_last_move".into(), "#B570E8".into()),
            ("scg_brush_red".into(), "#E8503C".into()),
            ("scg_brush_yellow".into(), "#FFC53D".into()),
        ]),
    );
    themes.insert(
        "claude_dark".into(),
        HashMap::from([
            ("color_accent".into(), "#DA7756".into()),
            (
                "color_accent_focus".into(),
                "rgba(218, 119, 86, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#E8896A".into()),
            (
                "color_accent_soft".into(),
                "rgba(218, 119, 86, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#5C231A".into()),
            ("color_bg_hover".into(), "#3A3A37".into()),
            ("color_bg_info".into(), "#0D2A3D".into()),
            ("color_bg_primary".into(), "#262624".into()),
            ("color_bg_secondary".into(), "#1F1E1D".into()),
            ("color_bg_success".into(), "#0D3312".into()),
            ("color_bg_surface".into(), "#30302E".into()),
            ("color_bg_warning".into(), "#4A3A00".into()),
            ("color_border".into(), "#3A3937".into()),
            ("color_database".into(), "#FFD700".into()),
            ("color_directory".into(), "#64B5F6".into()),
            ("color_error".into(), "#FF8A75".into()),
            ("color_info".into(), "#64B5F6".into()),
            ("color_nag_blunder".into(), "#FF6B5C".into()),
            ("color_nag_brilliant".into(), "#4A9EFF".into()),
            ("color_nag_good".into(), "#8BC34A".into()),
            ("color_nag_inaccuracy".into(), "#FFCF40".into()),
            ("color_nag_interesting".into(), "#A8D8A8".into()),
            ("color_nag_mistake".into(), "#DA7756".into()),
            ("color_nag_other".into(), "#8A887F".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#A8D8A8".into()),
            ("color_result_draw".into(), "#ABA99F".into()),
            ("color_result_win_b".into(), "#FF6B5C".into()),
            ("color_result_win_w".into(), "#4A9EFF".into()),
            ("color_selection_bg".into(), "#4A3B32".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(218, 119, 86, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#FFFFFF".into()),
            ("color_separator".into(), "#45443F".into()),
            ("color_success".into(), "#4CAF50".into()),
            ("color_text_comment".into(), "#E4B8DE".into()),
            ("color_text_error".into(), "#FF8A75".into()),
            ("color_text_info".into(), "#64B5F6".into()),
            ("color_text_muted".into(), "#8A887F".into()),
            ("color_text_on_accent".into(), "#FFFFFF".into()),
            ("color_text_primary".into(), "#E8E6DC".into()),
            ("color_text_secondary".into(), "#ABA99F".into()),
            ("color_text_success".into(), "#8BC34A".into()),
            ("color_text_warning".into(), "#FFCF40".into()),
            ("color_warning".into(), "#E0A800".into()),
            ("scg_brush_blue".into(), "#3DA0FF".into()),
            ("scg_brush_engine".into(), "#2AC8C0".into()),
            ("scg_brush_green".into(), "#35C04B".into()),
            ("scg_brush_last_move".into(), "#B570E8".into()),
            ("scg_brush_red".into(), "#E8503C".into()),
            ("scg_brush_yellow".into(), "#FFC53D".into()),
        ]),
    );
    themes.insert(
        "nord".into(),
        HashMap::from([
            ("color_accent".into(), "#88C0D0".into()),
            (
                "color_accent_focus".into(),
                "rgba(136, 192, 208, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#8FBCBB".into()),
            (
                "color_accent_soft".into(),
                "rgba(136, 192, 208, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#4C2626".into()),
            ("color_bg_hover".into(), "#434C5E".into()),
            ("color_bg_info".into(), "#2E3A4A".into()),
            ("color_bg_primary".into(), "#2E3440".into()),
            ("color_bg_secondary".into(), "#3B4252".into()),
            ("color_bg_success".into(), "#2B3A2B".into()),
            ("color_bg_surface".into(), "#3B4252".into()),
            ("color_bg_warning".into(), "#4A3D1A".into()),
            ("color_border".into(), "#434C5E".into()),
            ("color_database".into(), "#EBCB8B".into()),
            ("color_directory".into(), "#81A1C1".into()),
            ("color_error".into(), "#BF616A".into()),
            ("color_info".into(), "#81A1C1".into()),
            ("color_nag_blunder".into(), "#BF616A".into()),
            ("color_nag_brilliant".into(), "#81A1C1".into()),
            ("color_nag_good".into(), "#A3BE8C".into()),
            ("color_nag_inaccuracy".into(), "#EBCB8B".into()),
            ("color_nag_interesting".into(), "#8FBCBB".into()),
            ("color_nag_mistake".into(), "#D08770".into()),
            ("color_nag_other".into(), "#8891A3".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#A3BE8C".into()),
            ("color_result_draw".into(), "#8891A3".into()),
            ("color_result_win_b".into(), "#BF616A".into()),
            ("color_result_win_w".into(), "#81A1C1".into()),
            ("color_selection_bg".into(), "#5E81AC".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(94, 129, 172, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#4C566A".into()),
            ("color_success".into(), "#A3BE8C".into()),
            ("color_text_comment".into(), "#C9A6C4".into()),
            ("color_text_error".into(), "#BF616A".into()),
            ("color_text_info".into(), "#81A1C1".into()),
            ("color_text_muted".into(), "#9AA6B5".into()),
            ("color_text_on_accent".into(), "#2E3440".into()),
            ("color_text_primary".into(), "#ECEFF4".into()),
            ("color_text_secondary".into(), "#D8DEE9".into()),
            ("color_text_success".into(), "#A3BE8C".into()),
            ("color_text_warning".into(), "#EBCB8B".into()),
            ("color_warning".into(), "#EBCB8B".into()),
            ("scg_brush_blue".into(), "#8FB8E8".into()),
            ("scg_brush_engine".into(), "#7BD4E8".into()),
            ("scg_brush_green".into(), "#A6D18A".into()),
            ("scg_brush_last_move".into(), "#C49BC7".into()),
            ("scg_brush_red".into(), "#E06C75".into()),
            ("scg_brush_yellow".into(), "#F0C674".into()),
        ]),
    );
    themes.insert(
        "nord_light".into(),
        HashMap::from([
            ("color_accent".into(), "#5E81AC".into()),
            (
                "color_accent_focus".into(),
                "rgba(94, 129, 172, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#4C6A92".into()),
            (
                "color_accent_soft".into(),
                "rgba(94, 129, 172, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#F5DFDA".into()),
            ("color_bg_hover".into(), "#D8DEE9".into()),
            ("color_bg_info".into(), "#DDEAF5".into()),
            ("color_bg_primary".into(), "#ECEFF4".into()),
            ("color_bg_secondary".into(), "#E5E9F0".into()),
            ("color_bg_success".into(), "#E3EEDF".into()),
            ("color_bg_surface".into(), "#E5E9F0".into()),
            ("color_bg_warning".into(), "#F5ECD0".into()),
            ("color_border".into(), "#D8DEE9".into()),
            ("color_database".into(), "#C8952E".into()),
            ("color_directory".into(), "#5E81AC".into()),
            ("color_error".into(), "#BF616A".into()),
            ("color_info".into(), "#5E81AC".into()),
            ("color_nag_blunder".into(), "#BF616A".into()),
            ("color_nag_brilliant".into(), "#5E81AC".into()),
            ("color_nag_good".into(), "#7A9A6A".into()),
            ("color_nag_inaccuracy".into(), "#C8952E".into()),
            ("color_nag_interesting".into(), "#61908B".into()),
            ("color_nag_mistake".into(), "#D08770".into()),
            ("color_nag_other".into(), "#7B8496".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.35)".into()),
            ("color_pgn".into(), "#7A9A6A".into()),
            ("color_result_draw".into(), "#7B8496".into()),
            ("color_result_win_b".into(), "#BF616A".into()),
            ("color_result_win_w".into(), "#5E81AC".into()),
            ("color_selection_bg".into(), "#8CA9C7".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(94, 129, 172, 0.15)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#CBD3E1".into()),
            ("color_success".into(), "#7A9A6A".into()),
            ("color_text_comment".into(), "#6B5E7A".into()),
            ("color_text_error".into(), "#BF616A".into()),
            ("color_text_info".into(), "#5E81AC".into()),
            ("color_text_muted".into(), "#7B8496".into()),
            ("color_text_on_accent".into(), "#ECEFF4".into()),
            ("color_text_primary".into(), "#2E3440".into()),
            ("color_text_secondary".into(), "#3B4252".into()),
            ("color_text_success".into(), "#6A8A5A".into()),
            ("color_text_warning".into(), "#7C5E10".into()),
            ("color_warning".into(), "#C8952E".into()),
            ("scg_brush_blue".into(), "#8FB8E8".into()),
            ("scg_brush_engine".into(), "#7BD4E8".into()),
            ("scg_brush_green".into(), "#A6D18A".into()),
            ("scg_brush_last_move".into(), "#C49BC7".into()),
            ("scg_brush_red".into(), "#E06C75".into()),
            ("scg_brush_yellow".into(), "#F0C674".into()),
        ]),
    );
    themes.insert(
        "solarized_light".into(),
        HashMap::from([
            ("color_accent".into(), "#268BD2".into()),
            (
                "color_accent_focus".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#2273B0".into()),
            (
                "color_accent_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#F5DFDA".into()),
            ("color_bg_hover".into(), "#E4DDC7".into()),
            ("color_bg_info".into(), "#DDEEF5".into()),
            ("color_bg_primary".into(), "#FDF6E3".into()),
            ("color_bg_secondary".into(), "#EEE8D5".into()),
            ("color_bg_success".into(), "#EAF0D0".into()),
            ("color_bg_surface".into(), "#FDF6E3".into()),
            ("color_bg_warning".into(), "#F5ECD0".into()),
            ("color_border".into(), "#EEE8D5".into()),
            ("color_database".into(), "#B58900".into()),
            ("color_directory".into(), "#268BD2".into()),
            ("color_error".into(), "#DC322F".into()),
            ("color_info".into(), "#2AA198".into()),
            ("color_nag_blunder".into(), "#DC322F".into()),
            ("color_nag_brilliant".into(), "#268BD2".into()),
            ("color_nag_good".into(), "#859900".into()),
            ("color_nag_inaccuracy".into(), "#B58900".into()),
            ("color_nag_interesting".into(), "#2AA198".into()),
            ("color_nag_mistake".into(), "#CB4B16".into()),
            ("color_nag_other".into(), "#93A1A1".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.35)".into()),
            ("color_pgn".into(), "#859900".into()),
            ("color_result_draw".into(), "#93A1A1".into()),
            ("color_result_win_b".into(), "#DC322F".into()),
            ("color_result_win_w".into(), "#268BD2".into()),
            ("color_selection_bg".into(), "#268BD2".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#E4DDC7".into()),
            ("color_success".into(), "#859900".into()),
            ("color_text_comment".into(), "#47585C".into()),
            ("color_text_error".into(), "#DC322F".into()),
            ("color_text_info".into(), "#2AA198".into()),
            ("color_text_muted".into(), "#93A1A1".into()),
            ("color_text_on_accent".into(), "#FDF6E3".into()),
            ("color_text_primary".into(), "#657B83".into()),
            ("color_text_secondary".into(), "#839496".into()),
            ("color_text_success".into(), "#859900".into()),
            ("color_text_warning".into(), "#B58900".into()),
            ("color_warning".into(), "#B58900".into()),
            ("scg_brush_blue".into(), "#268BD2".into()),
            ("scg_brush_engine".into(), "#15B5A0".into()),
            ("scg_brush_green".into(), "#7FAF1D".into()),
            ("scg_brush_last_move".into(), "#6C71C4".into()),
            ("scg_brush_red".into(), "#DC322F".into()),
            ("scg_brush_yellow".into(), "#D4A200".into()),
        ]),
    );
    themes.insert(
        "gruvbox".into(),
        HashMap::from([
            ("color_accent".into(), "#FE8019".into()),
            (
                "color_accent_focus".into(),
                "rgba(254, 128, 25, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#D65D0E".into()),
            (
                "color_accent_soft".into(),
                "rgba(254, 128, 25, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#4A1E1E".into()),
            ("color_bg_hover".into(), "#504945".into()),
            ("color_bg_info".into(), "#1E3235".into()),
            ("color_bg_primary".into(), "#282828".into()),
            ("color_bg_secondary".into(), "#1D2021".into()),
            ("color_bg_success".into(), "#2B3A1F".into()),
            ("color_bg_surface".into(), "#3C3836".into()),
            ("color_bg_warning".into(), "#4A3C1F".into()),
            ("color_border".into(), "#504945".into()),
            ("color_database".into(), "#FABD2F".into()),
            ("color_directory".into(), "#83A598".into()),
            ("color_error".into(), "#FB4934".into()),
            ("color_info".into(), "#83A598".into()),
            ("color_nag_blunder".into(), "#FB4934".into()),
            ("color_nag_brilliant".into(), "#83A598".into()),
            ("color_nag_good".into(), "#B8BB26".into()),
            ("color_nag_inaccuracy".into(), "#FABD2F".into()),
            ("color_nag_interesting".into(), "#8EC07C".into()),
            ("color_nag_mistake".into(), "#FE8019".into()),
            ("color_nag_other".into(), "#A89984".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#B8BB26".into()),
            ("color_result_draw".into(), "#A89984".into()),
            ("color_result_win_b".into(), "#FB4934".into()),
            ("color_result_win_w".into(), "#83A598".into()),
            ("color_selection_bg".into(), "#458588".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(69, 133, 136, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#665C54".into()),
            ("color_success".into(), "#B8BB26".into()),
            ("color_text_comment".into(), "#B0967D".into()),
            ("color_text_error".into(), "#FB4934".into()),
            ("color_text_info".into(), "#83A598".into()),
            ("color_text_muted".into(), "#A89984".into()),
            ("color_text_on_accent".into(), "#282828".into()),
            ("color_text_primary".into(), "#EBDBB2".into()),
            ("color_text_secondary".into(), "#D5C4A1".into()),
            ("color_text_success".into(), "#B8BB26".into()),
            ("color_text_warning".into(), "#FABD2F".into()),
            ("color_warning".into(), "#D79921".into()),
            ("scg_brush_blue".into(), "#7BA8DD".into()),
            ("scg_brush_engine".into(), "#6FC8A9".into()),
            ("scg_brush_green".into(), "#B8BB26".into()),
            ("scg_brush_last_move".into(), "#D3869B".into()),
            ("scg_brush_red".into(), "#FB4934".into()),
            ("scg_brush_yellow".into(), "#FABD2F".into()),
        ]),
    );
    themes
}

fn bundled_board(background: &str) -> BoardStyleConfig {
    BoardStyleConfig {
        background: Some(background.into()),
        background_size: Some("cover".into()),
        ..Default::default()
    }
}

fn bundled_solid(light: &str, dark: &str) -> BoardStyleConfig {
    BoardStyleConfig {
        light: Some(light.into()),
        dark: Some(dark.into()),
        ..Default::default()
    }
}

fn bundled_piece_set(name: &str, extension: &str) -> PieceSetConfig {
    let asset =
        |color: &str, piece: &str| Some(format!("/piece/{name}/{color}{piece}.{extension}"));
    PieceSetConfig {
        builtin: None,
        wp: asset("w", "P"),
        wn: asset("w", "N"),
        wb: asset("w", "B"),
        wr: asset("w", "R"),
        wq: asset("w", "Q"),
        wk: asset("w", "K"),
        bp: asset("b", "P"),
        bn: asset("b", "N"),
        bb: asset("b", "B"),
        br: asset("b", "R"),
        bq: asset("b", "Q"),
        bk: asset("b", "K"),
    }
}

// ─── Paired wire/file configuration models ──────────────────────────────────
//
// Every configuration model exists twice: a camelCase "wire" struct shared
// with the frontend (and the legacy TOML migration path) and a snake_case
// `<Name>File` struct mirroring the on-disk TOML layout. `config_pair!`
// generates both structs plus their bridging `From` impls from one field
// list.
//
// Per-field kinds:
// - `copy`        plain access in both directions (Copy fields)
// - `clone`       `.clone()` when borrowing out of `&Wire`
// - `map_opt`     `Option<T>` converted element-wise
// - `map_opt_vec` `Option<Vec<T>>` converted element-wise
// - `map_opt_map` `Option<HashMap<String, T>>` converted element-wise
// - `direct`      bare `T` bridged through the nested pair's own `From`
//
// A field whose file-side type or serde attributes differ from the wire side
// declares them as `=> #[attr] FileType` after the wire type; otherwise the
// wire spelling is reused verbatim. `default(from_wire)` generates `Default`
// for the file struct by delegating to the wire type's default; `default(none)`
// leaves Default to derived or hand-written impls below (as for [`Config`],
// whose default bundles piece sets, boards, themes and keybindings).

fn config_pair_option_ref<'a, T, U>(value: &'a Option<T>) -> Option<U>
where
    U: From<&'a T>,
{
    value.as_ref().map(U::from)
}

fn config_pair_option_owned<T, U>(value: Option<T>) -> Option<U>
where
    U: From<T>,
{
    value.map(U::from)
}

fn config_pair_option_vec_ref<'a, T, U>(value: &'a Option<Vec<T>>) -> Option<Vec<U>>
where
    U: From<&'a T>,
{
    value.as_ref().map(|items| items.iter().map(U::from).collect())
}

fn config_pair_option_vec_owned<T, U>(value: Option<Vec<T>>) -> Option<Vec<U>>
where
    U: From<T>,
{
    value.map(|items| items.into_iter().map(U::from).collect())
}

fn config_pair_option_map_ref<'a, T, U>(
    value: &'a Option<HashMap<String, T>>,
) -> Option<HashMap<String, U>>
where
    U: From<&'a T>,
{
    value.as_ref().map(|entries| {
        entries
            .iter()
            .map(|(name, item)| (name.clone(), U::from(item)))
            .collect()
    })
}

fn config_pair_option_map_owned<T, U>(
    value: Option<HashMap<String, T>>,
) -> Option<HashMap<String, U>>
where
    U: From<T>,
{
    value.map(|entries| {
        entries
            .into_iter()
            .map(|(name, item)| (name, U::from(item)))
            .collect()
    })
}

macro_rules! config_pair_file_type {
    ($_wire_ty:ty, $file_ty:ty) => { $file_ty };
    ($wire_ty:ty,) => { $wire_ty };
}

macro_rules! config_pair_file_default {
    (from_wire, $wire:ident, $file:ident) => {
        impl Default for $file {
            fn default() -> Self {
                Self::from(&$wire::default())
            }
        }
    };
    (none, $_wire:ident, $_file:ident) => {};
}

macro_rules! config_pair_field_into_file {
    ($value:ident . $field:ident : copy) => { $value.$field };
    ($value:ident . $field:ident : clone) => { $value.$field.clone() };
    ($value:ident . $field:ident : map_opt) => { config_pair_option_ref(&$value.$field) };
    ($value:ident . $field:ident : map_opt_vec) => { config_pair_option_vec_ref(&$value.$field) };
    ($value:ident . $field:ident : map_opt_map) => { config_pair_option_map_ref(&$value.$field) };
    ($value:ident . $field:ident : direct) => { (&$value.$field).into() };
}

macro_rules! config_pair_field_into_wire {
    ($value:ident . $field:ident : copy) => { $value.$field };
    ($value:ident . $field:ident : clone) => { $value.$field };
    ($value:ident . $field:ident : map_opt) => { config_pair_option_owned($value.$field) };
    ($value:ident . $field:ident : map_opt_vec) => { config_pair_option_vec_owned($value.$field) };
    ($value:ident . $field:ident : map_opt_map) => { config_pair_option_map_owned($value.$field) };
    ($value:ident . $field:ident : direct) => { $value.$field.into() };
}

macro_rules! config_pair {
    (
        $(#[$wire_doc:meta])*
        wire $wire:ident {
            // `:path` (not `:ident`) so derivations can name helper-owning
            // derive macros by full path (`specta::Type`): a bare imported
            // name in macro-generated `#[derive(..)]` does not register its
            // helper attributes for likewise-generated `#[specta(..)]` fields.
            derives($($wire_derive:path),* $(,)?)
            attrs($($wire_attr:meta),* $(,)?)
        }
        $(#[$file_doc:meta])*
        file $file:ident {
            derives($($file_derive:path),* $(,)?)
            attrs($($file_attr:meta),* $(,)?)
            default($file_default:ident)
        }
        fields {
            $(
                $(#[$wire_field_attr:meta])*
                $field:ident : $wire_ty:ty
                $(=> $(#[$file_field_attr:meta])* $($file_ty:ty)?)?
                : $kind:ident
            ),* $(,)?
        }
    ) => {
        $(#[$wire_doc])*
        #[derive($($wire_derive),*)]
        $(#[$wire_attr])*
        pub struct $wire {
            $(
                $(#[$wire_field_attr])*
                pub $field: $wire_ty,
            )*
        }

        $(#[$file_doc])*
        #[derive($($file_derive),*)]
        $(#[$file_attr])*
        pub struct $file {
            $(
                $(#[$wire_field_attr])*
                $( $(#[$file_field_attr])* )?
                pub $field: config_pair_file_type!(
                    $wire_ty,
                    $($($file_ty)?)?
                ),
            )*
        }

        impl From<&$wire> for $file {
            fn from(value: &$wire) -> Self {
                Self {
                    $(
                        $field: config_pair_field_into_file!(value . $field : $kind),
                    )*
                }
            }
        }

        impl From<$file> for $wire {
            fn from(value: $file) -> Self {
                Self {
                    $(
                        $field: config_pair_field_into_wire!(value . $field : $kind),
                    )*
                }
            }
        }

        config_pair_file_default!($file_default, $wire, $file);
    };
}

config_pair! {
    wire Config {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    /// The on-disk representation. Keep this separate from the Tauri DTO because
    /// TOML is snake_case while the frontend contract is camelCase.
    file ConfigFile {
        derives(Serialize, Deserialize, Clone)
        attrs(serde(default))
        default(from_wire)
    }
    fields {
        favorites: Vec<String> : clone,
        pinned_folders: Vec<String> : clone,
        default_directory: Option<String> : clone,
        reference_database: Option<String> : clone,
        max_history: Option<u32> : copy,
        font_size: Option<f64> : copy,
        icon_size: Option<String> : clone,
        columns: Option<Vec<ColumnConfig>> => Option<Vec<ColumnConfigFile>> : map_opt_vec,
        theme_mode: Option<String> : clone,
        light_theme: Option<String> : clone,
        dark_theme: Option<String> : clone,
        themes: Option<HashMap<String, HashMap<String, String>>> : clone,
        piece_set: Option<String> : clone,
        board_style: Option<String> : clone,
        piece_sets: Option<HashMap<String, PieceSetConfig>> =>
            Option<HashMap<String, PieceSetConfigFile>> : map_opt_map,
        boards: Option<HashMap<String, BoardStyleConfig>> =>
            Option<HashMap<String, BoardStyleConfigFile>> : map_opt_map,
        engines: Option<Vec<EngineConfig>> => Option<Vec<EngineConfigFile>> : map_opt_vec,
        max_depth: Option<u32> : copy,
        write_eval_policy: Option<String> : clone,
        explorer_sort: Option<ExplorerSortConfig> => Option<ExplorerSortConfigFile> : map_opt,
        game_viewer: Option<GameViewerConfig> => Option<GameViewerConfigFile> : map_opt,
        board_behavior: Option<BoardBehaviorConfig> => Option<BoardBehaviorConfigFile> : map_opt,
        board_animation_duration: Option<u32> : copy,
        #[serde(default)]
        disable_stockfish_autodetect: Option<bool> : copy,
        check_for_updates: Option<bool> : copy,
        keybindings: HashMap<String, Vec<String>> : clone,
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut piece_sets = HashMap::new();
        for (name, extension) in [
            ("alpha", "svg"),
            ("cburnett", "svg"),
            ("chessbase", "png"),
            ("classic", "png"),
            ("companion", "svg"),
            ("diagram", "png"),
            ("dyche", "png"),
            ("fresca", "svg"),
            ("leipzig", "png"),
            ("merida", "svg"),
            ("neo", "png"),
        ] {
            piece_sets.insert(name.into(), bundled_piece_set(name, extension));
        }
        let mut boards = HashMap::new();
        boards.insert(
            "brown".into(),
            BoardStyleConfig {
                builtin: Some("brown".into()),
                ..Default::default()
            },
        );
        boards.insert(
            "blue-marble".into(),
            bundled_board("/boards/blue-marble.jpg"),
        );
        boards.insert("maple".into(), bundled_board("/boards/maple.jpg"));
        boards.insert("metal".into(), bundled_board("/boards/metal.jpg"));
        boards.insert("wood".into(), bundled_board("/boards/wood.jpg"));
        boards.insert("slate".into(), bundled_solid("#E2E8EE", "#5F7D95"));
        boards.insert("navy".into(), bundled_solid("#D9E4F5", "#334E7A"));
        boards.insert("teal".into(), bundled_solid("#D3E8E4", "#2C7A74"));
        boards.insert("burgundy".into(), bundled_solid("#ECD9D9", "#78363E"));
        boards.insert(
            "lichess-blue".into(),
            bundled_solid("#DEE3E6", "#8CA2AD"),
        );
        boards.insert(
            "lichess-gray".into(),
            bundled_solid("#E8E8E8", "#7D7D7D"),
        );
        boards.insert("green".into(), bundled_solid("#FFFFDD", "#86A666"));
        boards.insert("linen".into(), bundled_board("/boards/linen.svg"));
        boards.insert(
            "theme".into(),
            bundled_solid("var(--color-bg-surface)", "var(--color-selection-bg)"),
        );
        Self {
            favorites: Vec::new(),
            pinned_folders: Vec::new(),
            default_directory: None,
            reference_database: None,
            max_history: Some(100),
            font_size: Some(0.95),
            icon_size: Some("medium".into()),
            columns: None,
            theme_mode: Some("system".into()),
            light_theme: None,
            dark_theme: None,
            themes: Some(default_themes()),
            piece_set: Some("companion".into()),
            board_style: Some("maple".into()),
            piece_sets: Some(piece_sets),
            boards: Some(boards),
            engines: None,
            max_depth: Some(18),
            write_eval_policy: Some("never".into()),
            explorer_sort: Some(ExplorerSortConfig::default()),
            game_viewer: Some(GameViewerConfig::default()),
            board_behavior: Some(BoardBehaviorConfig::default()),
            board_animation_duration: Some(150),
            disable_stockfish_autodetect: None,
            check_for_updates: Some(true),
            keybindings: default_keybindings(),
        }
    }
}

pub fn default_keybindings() -> HashMap<String, Vec<String>> {
    let mut bindings = HashMap::new();
    macro_rules! bind {
        ($id:literal => [$($key:literal),* $(,)?]) => {
            bindings.insert($id.into(), vec![$($key.into()),*]);
        };
    }
    bind!("game.save" => ["Primary+S"]);
    bind!("game.copy" => ["Primary+C"]);
    bind!("game.paste" => ["Primary+V"]);
    bind!("game.undo" => ["Primary+Z"]);
    bind!("game.redo" => ["Primary+Shift+Z", "Primary+Y"]);
    bind!("game.play-pause" => ["P"]);
    bind!("game.edit-metadata" => ["F2"]);
    bind!("game.clear-annotations" => []);
    bind!("game.analyze" => ["Primary+Shift+A"]);
    bind!("game.cancel-analysis" => []);
    bind!("game.paste-as-mainline" => []);
    bind!("game.paste-as-variation" => []);
    bind!("game.cancel-paste" => []);
    bind!("game.save-confirm" => []);
    bind!("game.set-position" => ["F4"]);
    bind!("game.set-position-confirm" => []);
    bind!("game-transfer.confirm" => []);
    bind!("game-transfer.cancel" => []);
    bind!("game-transfer.abort" => []);
    bind!("move.advance" => ["ArrowRight", "J"]);
    bind!("move.advance-mainline" => ["Shift+ArrowRight"]);
    bind!("move.back" => ["ArrowLeft", "K"]);
    bind!("move.first" => ["ArrowUp", "Home"]);
    bind!("move.last" => ["ArrowDown", "End"]);
    bind!("game.next" => ["Ctrl+PageDown"]);
    bind!("game.previous" => ["Ctrl+PageUp"]);
    bind!("move.insert" => []);
    bind!("move.insert-mainline" => []);
    bind!("move.insert-variation" => []);
    bind!("move.insert-engine-move" => ["Space"]);
    bind!("move.insert-engine-move-mainline" => []);
    bind!("move.insert-engine-move-variation" => []);
    bind!("move.jump-to-ply" => []);
    bind!("move.user-move" => []);
    bind!("move.promote-pawn" => []);
    bind!("move.cancel-promotion" => []);
    bind!("move.cancel-insert" => []);
    bind!("game.dismiss-menus" => ["Escape"]);
    bind!("game.edit-comment" => []);
    bind!("game.edit-initial-comment" => []);
    bind!("game.edit-annotations" => []);
    bind!("game.remove-comment" => []);
    bind!("game.remove-drawings" => []);
    bind!("game.delete-variation" => []);
    bind!("game.promote-variation" => []);
    bind!("game.delete-from-here" => []);
    bind!("game.toggle-clocks-hidden" => []);
    bind!("game.toggle-clocks-seconds" => []);
    bind!("game.toggle-clocks-fractional" => []);
    bind!("board.flip" => ["F"]);
    bind!("board.toggle-drawings" => ["D"]);
    bind!("board.toggle-nav" => ["N"]);
    bind!("board.change-drawings" => []);
    bind!("board.open-settings" => []);
    bind!("engine.toggle" => ["L"]);
    bind!("engine.enable" => []);
    bind!("engine.disable" => []);
    bind!("engine.increase-lines" => ["Shift+Plus", "Equals"]);
    bind!("engine.decrease-lines" => ["Minus"]);
    bind!("engine.open-pane" => []);
    bind!("engine.close-pane" => []);
    bind!("engine.toggle-pane" => ["Primary+E"]);
    bind!("engine.toggle-pause" => ["Shift+L"]);
    bind!("engine.open-settings" => []);
    bind!("variation.select" => []);
    bind!("variation.previous" => ["ArrowUp", "K"]);
    bind!("variation.next" => ["ArrowDown", "J"]);
    bind!("variation.confirm" => ["ArrowRight", "Enter"]);
    bind!("variation.cancel" => ["ArrowLeft"]);
    bind!("move-edit.save" => ["Primary+Enter"]);
    bind!("annotations.clear.confirm" => ["Primary+Enter"]);
    bind!("context-menu.dismiss" => ["Escape"]);
    bind!("board-filter.clear-palette" => ["Escape"]);
    bind!("explorer.select-next" => ["ArrowDown", "J"]);
    bind!("explorer.select-previous" => ["ArrowUp", "K"]);
    bind!("explorer.activate" => ["Enter"]);
    bind!("explorer.clear-selection" => ["Escape"]);
    bind!("explorer.select-all" => ["Primary+A"]);
    bind!("explorer.navigate-back" => ["Backspace"]);
    bind!("explorer.go-up" => ["Alt+ArrowUp"]);
    bind!("game.new-game" => ["Primary+N"]);
    bind!("app.open-settings" => ["Primary+,"]);
    bind!("explorer.focus-address" => ["Primary+L"]);
    bind!("explorer.open-clipboard" => ["Alt+C"]);
    bind!("explorer.focus-favorites" => ["Primary+1"]);
    bind!("explorer.focus-items" => ["Primary+2"]);
    bind!("explorer.favorite-select-next" => ["ArrowDown", "J"]);
    bind!("explorer.favorite-select-previous" => ["ArrowUp", "K"]);
    bind!("app.toggle-keybindings" => ["F1"]);
    bind!("explorer.new-database" => []);
    bind!("explorer.new-pgn-database" => []);
    bind!("explorer.new-folder" => []);
    bind!("explorer.delete" => ["Delete"]);
    bind!("explorer.rename" => ["F2"]);
    bind!("explorer.refresh" => ["F5"]);
    bind!("explorer.open-new-window" => ["Alt+Enter"]);
    bind!("explorer.purge-deleted" => []);
    bind!("explorer.toggle-favorite" => []);
    bind!("explorer.open-properties" => []);
    bind!("explorer.import-confirm" => []);
    bind!("explorer.import-cancel" => []);
    bind!("explorer.import-abort" => []);
    bind!("explorer.sort-by-name" => []);
    bind!("explorer.sort-by-type" => []);
    bind!("explorer.sort-by-size" => []);
    bind!("explorer.sort-by-mtime" => []);
    bind!("db.import" => []);
    bind!("db.export-selection" => []);
    bind!("explorer.sort-ascending" => []);
    bind!("explorer.sort-descending" => []);
    bind!("explorer.extend-selection-down" => ["Shift+ArrowDown", "Shift+J"]);
    bind!("explorer.extend-selection-up" => ["Shift+ArrowUp", "Shift+K"]);
    bind!("db.focus-games" => ["Primary+3"]);
    bind!("table.select-row" => []);
    bind!("table.range-select" => []);
    bind!("table.toggle-select" => []);
    bind!("table.select-next" => ["ArrowDown", "J"]);
    bind!("table.select-previous" => ["ArrowUp", "K"]);
    bind!("table.select-first" => ["Home"]);
    bind!("table.select-last" => ["End"]);
    bind!("table.extend-selection-down" => ["Shift+J"]);
    bind!("table.extend-selection-up" => ["Shift+K"]);
    bind!("table.extend-selection-first" => ["Shift+Home"]);
    bind!("table.extend-selection-last" => ["Shift+End"]);
    bind!("table.page-up" => ["PageUp"]);
    bind!("table.page-down" => ["PageDown"]);
    bind!("table.activate" => ["Enter"]);
    bind!("table.clear-selection" => ["Escape"]);
    bind!("table.select-all" => ["Primary+A"]);
    bind!("table.copy" => ["Primary+C"]);
    bind!("table.paste" => ["Primary+V"]);
    bind!("table.delete" => ["Delete"]);
    bind!("address.navigate" => ["Enter"]);
    bind!("entity-search.submit" => ["Enter"]);
    bind!("name-dialog.submit" => ["Enter"]);
    bind!("db.toggle-filter" => ["Alt+F"]);
    bind!("db.clear-filter" => []);
    bind!("db.append-to-app-clipboard" => []);
    bind!("db.delete-games" => []);
    bind!("db.analyze-games" => []);
    bind!("db.open-crosstable" => ["T"]);
    bind!("clipboard.move-games" => []);
    bind!("clipboard.clear-app-clipboard" => []);
    bind!("clipboard.delete-games" => []);
    bind!("dialog.confirm" => []);
    bind!("dialog.cancel" => []);
    bind!("dialog.discard" => []);
    bindings
}

config_pair! {
    wire PieceSetConfig {
        derives(Serialize, Deserialize, Clone, Default, specta::Type)
        attrs(serde(rename_all = "camelCase"))
    }
    file PieceSetConfigFile {
        derives(Serialize, Deserialize, Clone, Default)
        attrs()
        default(none)
    }
    fields {
        builtin: Option<String> : clone,
        wp: Option<String> : clone,
        wn: Option<String> : clone,
        wb: Option<String> : clone,
        wr: Option<String> : clone,
        wq: Option<String> : clone,
        wk: Option<String> : clone,
        bp: Option<String> : clone,
        bn: Option<String> : clone,
        bb: Option<String> : clone,
        br: Option<String> : clone,
        bq: Option<String> : clone,
        bk: Option<String> : clone,
    }
}

config_pair! {
    wire BoardStyleConfig {
        derives(Serialize, Deserialize, Clone, Default, specta::Type)
        attrs(serde(rename_all = "camelCase"))
    }
    file BoardStyleConfigFile {
        derives(Serialize, Deserialize, Clone, Default)
        attrs()
        default(none)
    }
    fields {
        builtin: Option<String> : clone,
        background: Option<String> : clone,
        background_size: Option<String> : clone,
        light: Option<String> : clone,
        dark: Option<String> : clone,
        #[serde(default)]
        squares: HashMap<String, String> : clone,
    }
}

config_pair! {
    wire ExplorerSortConfig {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    file ExplorerSortConfigFile {
        derives(Serialize, Deserialize, Clone)
        attrs(serde(default))
        default(none)
    }
    fields {
        sort_by: String : clone,
        direction: String : clone,
    }
}

impl Default for ExplorerSortConfig {
    fn default() -> Self {
        Self {
            sort_by: "type".into(),
            direction: "asc".into(),
        }
    }
}

impl Default for ExplorerSortConfigFile {
    fn default() -> Self {
        Self {
            sort_by: "type".into(),
            direction: "asc".into(),
        }
    }
}

config_pair! {
    wire BoardBehaviorConfig {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    file BoardBehaviorConfigFile {
        derives(Serialize, Deserialize, Clone)
        attrs(serde(default))
        default(from_wire)
    }
    fields {
        #[serde(default = "default_bool_true")]
        show_dests: bool : copy,
        #[serde(default = "default_bool_true")]
        draggable: bool : copy,
        #[serde(default = "default_bool_true")]
        highlight_last_move: bool : copy,
        #[serde(default = "default_bool_true")]
        highlight_check: bool : copy,
        #[serde(default = "default_bool_true")]
        show_coordinates: bool : copy,
        #[serde(default = "default_bool_true")]
        show_engine_arrows: bool : copy,
        #[serde(default = "default_bool_true")]
        show_move_annotations: bool : copy,
        last_move_highlight: String =>
            #[serde(default = "default_last_move_highlight")] String : clone,
    }
}

impl Default for BoardBehaviorConfig {
    fn default() -> Self {
        Self {
            show_dests: true,
            draggable: true,
            highlight_last_move: true,
            highlight_check: true,
            show_coordinates: true,
            show_engine_arrows: true,
            show_move_annotations: true,
            last_move_highlight: "squares".into(),
        }
    }
}

fn default_bool_true() -> bool {
    true
}

fn default_last_move_highlight() -> String {
    "squares".into()
}

fn default_mouse_wheel() -> String {
    "mainline".into()
}
fn default_board_orientation() -> String {
    "last_used".into()
}
fn default_clock_pane() -> String {
    "when_available".into()
}
fn default_engine_pane() -> String {
    "always".into()
}
fn default_autoplay_interval_ms() -> u32 {
    1500
}
fn default_notation_style() -> String {
    "standard".into()
}
fn default_move_input() -> String {
    "heumas".into()
}

config_pair! {
    wire GameViewerConfig {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    file GameViewerConfigFile {
        derives(Serialize, Deserialize, Clone)
        attrs(serde(default))
        default(none)
    }
    fields {
        mouse_wheel: String =>
            #[serde(default = "default_mouse_wheel")] String : clone,
        board_orientation: String =>
            #[serde(default = "default_board_orientation")] String : clone,
        clock_pane: String =>
            #[serde(default = "default_clock_pane")] String : clone,
        engine_pane: String =>
            #[serde(default = "default_engine_pane")] String : clone,
        show_navigation_buttons: bool =>
            #[serde(default)] bool : copy,
        autoplay_interval_ms: u32 =>
            #[serde(default = "default_autoplay_interval_ms")] u32 : copy,
        notation_style: String =>
            #[serde(default = "default_notation_style")] String : clone,
        move_input: String =>
            #[serde(default = "default_move_input")] String : clone,
    }
}

impl Default for GameViewerConfig {
    fn default() -> Self {
        Self {
            mouse_wheel: default_mouse_wheel(),
            board_orientation: default_board_orientation(),
            clock_pane: default_clock_pane(),
            engine_pane: default_engine_pane(),
            show_navigation_buttons: false,
            autoplay_interval_ms: default_autoplay_interval_ms(),
            notation_style: default_notation_style(),
            move_input: default_move_input(),
        }
    }
}

impl Default for GameViewerConfigFile {
    fn default() -> Self {
        Self {
            mouse_wheel: default_mouse_wheel(),
            board_orientation: default_board_orientation(),
            clock_pane: default_clock_pane(),
            engine_pane: default_engine_pane(),
            show_navigation_buttons: false,
            autoplay_interval_ms: default_autoplay_interval_ms(),
            notation_style: default_notation_style(),
            move_input: default_move_input(),
        }
    }
}

config_pair! {
    wire EngineConfig {
        derives(Serialize, Deserialize, Clone, Default, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    file EngineConfigFile {
        // `Type` only so the wire `#[specta(..)]` override below (copied onto
        // this mirror struct by `config_pair!`) resolves; never exported.
        derives(Serialize, Deserialize, Clone, Default, specta::Type)
        attrs(serde(default))
        default(none)
    }
    fields {
        name: String : clone,
        path: String : clone,
        settings: EngineSettings => EngineSettingsFile : direct,
        #[serde(default, skip_serializing_if = "HashMap::is_empty")]
        // Specta override: advanced values are JSON scalars (see JsonScalar);
        // the full `Value` union is unexportable (BigInt-style `Number`).
        #[specta(type = HashMap<String, crate::JsonScalar>)]
        advanced: HashMap<String, serde_json::Value> : clone,
    }
}

config_pair! {
    wire EngineSettings {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"), serde(default))
    }
    file EngineSettingsFile {
        // `Type` only so the wire `#[specta(..)]` field overrides (copied
        // onto this mirror struct by `config_pair!`, like all wire field
        // attributes) resolve: this TOML-side type is never exported.
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(default))
        default(from_wire)
    }
    fields {
        // Specta overrides: UCI spin values are BigInt-style i64 in Rust but
        // cross IPC as JSON numbers; the frontend contract is `number`.
        #[specta(type = specta_typescript::Number)]
        threads: i64 : copy,
        #[specta(type = specta_typescript::Number)]
        hash: i64 : copy,
        #[specta(type = specta_typescript::Number)]
        multi_pv: i64 : copy,
        #[specta(type = specta_typescript::Number)]
        move_overhead: i64 : copy,
        ponder: bool : copy,
        own_book: bool : copy,
        limit_strength: bool : copy,
    }
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            threads: 4,
            hash: 128,
            multi_pv: 1,
            move_overhead: 10,
            ponder: false,
            own_book: true,
            limit_strength: false,
        }
    }
}

config_pair! {
    wire ColumnConfig {
        derives(Serialize, Deserialize, Clone, specta::Type)
        attrs(serde(rename_all = "camelCase"))
    }
    file ColumnConfigFile {
        derives(Serialize, Deserialize, Clone)
        attrs()
        default(none)
    }
    fields {
        key: String : clone,
        visible: bool : copy,
        width: f64 : copy,
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StyleCatalog {
    pub piece_sets: Vec<String>,
    pub board_styles: Vec<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDiagnostic {
    pub category: String,
    pub name: Option<String>,
    pub key: Option<String>,
    pub message: String,
}

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLoadStatus {
    pub kind: String,
    pub path: String,
    pub message: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLoadResult {
    pub config: Config,
    pub status: ConfigLoadStatus,
}

// ─── Lifecycle: load / parse / migrate / sanitize / write ───────────────────

const VALID_WRITE_EVAL_POLICIES: [&str; 3] = ["overwrite", "write_missing", "never"];
const VALID_EXPLORER_SORT_BY: [&str; 4] = ["name", "type", "size", "mtime"];
const VALID_EXPLORER_SORT_DIRECTION: [&str; 2] = ["asc", "desc"];
const VALID_NOTATION_STYLES: [&str; 2] = ["standard", "figurine"];
const VALID_MOVE_INPUTS: [&str; 2] = ["cg", "heumas"];
const VALID_LAST_MOVE_HIGHLIGHTS: [&str; 2] = ["squares", "arrow"];

pub fn config_path() -> PathBuf {
    crate::paths::config_path()
}

/// A partial configuration update: only the fields present in the payload are
/// applied. The frontend sends it with every settings change and it is
/// broadcast back on the `config-changed` event, so listeners can mutate
/// exactly the changed keys without refetching the whole configuration.
///
/// Most fields are plain `Option`s: absent key leaves the field untouched, a
/// value replaces it. The fields the UI clears with `null` (`theme_mode`,
/// `light_theme`, `dark_theme`, `reference_database`) are tri-state
/// `Option<Option<T>>`: absent key leaves the field untouched, an explicit
/// JSON `null` clears it, a value sets it.
#[derive(Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorites: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_directory: Option<String>,
    #[serde(deserialize_with = "double_option", skip_serializing_if = "Option::is_none")]
    // Specta override: the custom deserializer collapses the Rust tri-state
    // onto the wire shape `string | null` (absent key = untouched).
    #[specta(type = Option<String>)]
    pub reference_database: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_history: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnConfig>>,
    #[serde(deserialize_with = "double_option", skip_serializing_if = "Option::is_none")]
    // Specta override: the custom deserializer collapses the Rust tri-state
    // onto the wire shape `string | null` (absent key = untouched).
    #[specta(type = Option<String>)]
    pub theme_mode: Option<Option<String>>,
    #[serde(deserialize_with = "double_option", skip_serializing_if = "Option::is_none")]
    // Specta override: the custom deserializer collapses the Rust tri-state
    // onto the wire shape `string | null` (absent key = untouched).
    #[specta(type = Option<String>)]
    pub light_theme: Option<Option<String>>,
    #[serde(deserialize_with = "double_option", skip_serializing_if = "Option::is_none")]
    // Specta override: the custom deserializer collapses the Rust tri-state
    // onto the wire shape `string | null` (absent key = untouched).
    #[specta(type = Option<String>)]
    pub dark_theme: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub themes: Option<HashMap<String, HashMap<String, String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece_set: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece_sets: Option<HashMap<String, PieceSetConfig>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boards: Option<HashMap<String, BoardStyleConfig>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engines: Option<Vec<EngineConfig>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_eval_policy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explorer_sort: Option<ExplorerSortConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_viewer: Option<GameViewerConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_behavior: Option<BoardBehaviorConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_animation_duration: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_stockfish_autodetect: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_for_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keybindings: Option<HashMap<String, Vec<String>>>,
}

/// Deserializes a tri-state patch field: JSON `null` → `Some(None)` (clear),
/// a value → `Some(Some(..))` (set); an absent key stays `None` (untouched)
/// via the struct's `#[serde(default)]`.
fn double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Applies only the fields present in `patch` onto `config`.
pub fn apply_patch(config: &mut Config, patch: &ConfigPatch) {
    if let Some(value) = &patch.favorites {
        config.favorites = value.clone();
    }
    if let Some(value) = &patch.pinned_folders {
        config.pinned_folders = value.clone();
    }
    if let Some(value) = &patch.default_directory {
        config.default_directory = Some(value.clone());
    }
    match &patch.reference_database {
        None => {}
        Some(None) => config.reference_database = None,
        Some(Some(value)) => config.reference_database = Some(value.clone()),
    }
    if let Some(value) = patch.max_history {
        config.max_history = Some(value);
    }
    if let Some(value) = patch.font_size {
        config.font_size = Some(value);
    }
    if let Some(value) = &patch.icon_size {
        config.icon_size = Some(value.clone());
    }
    if let Some(value) = &patch.columns {
        config.columns = Some(value.clone());
    }
    match &patch.theme_mode {
        None => {}
        Some(None) => config.theme_mode = None,
        Some(Some(value)) => config.theme_mode = Some(value.clone()),
    }
    match &patch.light_theme {
        None => {}
        Some(None) => config.light_theme = None,
        Some(Some(value)) => config.light_theme = Some(value.clone()),
    }
    match &patch.dark_theme {
        None => {}
        Some(None) => config.dark_theme = None,
        Some(Some(value)) => config.dark_theme = Some(value.clone()),
    }
    if let Some(value) = &patch.themes {
        config.themes = Some(value.clone());
    }
    if let Some(value) = &patch.piece_set {
        config.piece_set = Some(value.clone());
    }
    if let Some(value) = &patch.board_style {
        config.board_style = Some(value.clone());
    }
    if let Some(value) = &patch.piece_sets {
        config.piece_sets = Some(value.clone());
    }
    if let Some(value) = &patch.boards {
        config.boards = Some(value.clone());
    }
    if let Some(value) = &patch.engines {
        config.engines = Some(value.clone());
    }
    if let Some(value) = patch.max_depth {
        config.max_depth = Some(value);
    }
    if let Some(value) = &patch.write_eval_policy {
        config.write_eval_policy = Some(value.clone());
    }
    if let Some(value) = &patch.explorer_sort {
        config.explorer_sort = Some(value.clone());
    }
    if let Some(value) = &patch.game_viewer {
        config.game_viewer = Some(value.clone());
    }
    if let Some(value) = &patch.board_behavior {
        config.board_behavior = Some(value.clone());
    }
    if let Some(value) = patch.board_animation_duration {
        config.board_animation_duration = Some(value);
    }
    if let Some(value) = patch.disable_stockfish_autodetect {
        config.disable_stockfish_autodetect = Some(value);
    }
    if let Some(value) = patch.check_for_updates {
        config.check_for_updates = Some(value);
    }
    if let Some(value) = &patch.keybindings {
        config.keybindings = value.clone();
    }
}

pub fn sanitize_config(config: &mut Config) -> bool {
    let mut changed = false;
    let defaults = Config::default();
    // An empty string carries no information: clear it. A path that does not
    // currently resolve is deliberately kept — the drive may be unmounted or
    // the database renamed — and is surfaced as a diagnostic instead.
    if config
        .reference_database
        .as_ref()
        .is_some_and(|path| path.trim().is_empty())
    {
        config.reference_database = None;
        changed = true;
    }
    if config.max_depth.is_none_or(|depth| depth < 1) {
        config.max_depth = defaults.max_depth;
        changed = true;
    }
    let policy_is_valid = config
        .write_eval_policy
        .as_deref()
        .is_some_and(|policy| VALID_WRITE_EVAL_POLICIES.contains(&policy));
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
    if let Some(viewer) = config.game_viewer.as_mut() {
        let notation_style_is_valid =
            VALID_NOTATION_STYLES.contains(&viewer.notation_style.as_str());
        if !notation_style_is_valid {
            viewer.notation_style = default_notation_style();
            changed = true;
        }
        let move_input_is_valid =
            VALID_MOVE_INPUTS.contains(&viewer.move_input.as_str());
        if !move_input_is_valid {
            viewer.move_input = default_move_input();
            changed = true;
        }
    }
    if let Some(behavior) = config.board_behavior.as_mut() {
        let last_move_highlight_is_valid = VALID_LAST_MOVE_HIGHLIGHTS
            .contains(&behavior.last_move_highlight.as_str());
        if !last_move_highlight_is_valid {
            behavior.last_move_highlight = default_last_move_highlight();
            changed = true;
        }
    }
    changed |= prune_retired_board_styles(config);
    changed |= merge_bundled_styles(config);
    changed
}

/// Board styles retired from the bundled catalog: the name plus the stock
/// background asset they shipped with. Config files written by older versions
/// still carry these tables, and `merge_bundled_styles` below only ever adds
/// entries — so without pruning, a retired board would linger in `boards`
/// (and therefore in the settings dropdown) even though its asset is gone.
const RETIRED_BOARD_STYLES: [(&str, &str); 1] =
    [("green-plastic", "/boards/green-plastic.png")];

/// Removes retired bundled board entries left over from older configs.
/// Only untouched stock entries are removed: a retired entry the user
/// customized (different background or any colors) is kept as their own
/// custom board. A selection pointing at a removed or otherwise undefined
/// retired entry is remapped to `maple`, matching the runtime fallback.
/// Returns `true` if anything changed.
fn prune_retired_board_styles(config: &mut Config) -> bool {
    let mut changed = false;
    for (name, stock_background) in RETIRED_BOARD_STYLES {
        if let Some(boards) = config.boards.as_mut() {
            let is_stock = boards.get(name).is_some_and(|board| {
                board.builtin.is_none()
                    && board.background.as_deref() == Some(stock_background)
                    && board.light.is_none()
                    && board.dark.is_none()
                    && board.squares.is_empty()
            });
            if is_stock {
                boards.remove(name);
                changed = true;
            }
        }
        if config.board_style.as_deref() == Some(name)
            && !config
                .boards
                .as_ref()
                .is_some_and(|boards| boards.contains_key(name))
        {
            config.board_style = Some("maple".into());
            changed = true;
        }
    }
    changed
}

/// Ensures every bundled piece set, board style and theme is present in the
/// config's `piece_sets`/`boards`/`themes` maps. Legacy or manually condensed
/// config files may list only a subset (e.g. `brown`); bundled styles are
/// always available regardless, so this fills the gaps to keep the maps
/// consistent with the full catalog. Only missing entries are added — user
/// customizations of bundled entries are never overwritten.
/// Returns `true` if anything was added.
fn merge_bundled_styles(config: &mut Config) -> bool {
    let defaults = Config::default();
    let mut changed = false;
    if let Some(sets) = config.piece_sets.as_mut()
        && let Some(bundled) = defaults.piece_sets.as_ref()
    {
        for (name, set) in bundled {
            if !sets.contains_key(name) {
                sets.insert(name.clone(), set.clone());
                changed = true;
            }
        }
    }
    if let Some(boards) = config.boards.as_mut()
        && let Some(bundled) = defaults.boards.as_ref()
    {
        for (name, board) in bundled {
            if !boards.contains_key(name) {
                boards.insert(name.clone(), board.clone());
                changed = true;
            }
        }
    }
    if let Some(themes) = config.themes.as_mut()
        && let Some(bundled) = defaults.themes.as_ref()
    {
        for (name, theme) in bundled {
            if !themes.contains_key(name) {
                themes.insert(name.clone(), theme.clone());
                changed = true;
            }
        }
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

pub fn parse_config(content: &str) -> Result<(Config, bool, bool), toml::de::Error> {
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

pub fn merge_default_keybindings(config: &mut Config) -> bool {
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
    ("move.first", &["ArrowUp"], &["ArrowUp", "Home"]),
    ("move.last", &["ArrowDown"], &["ArrowDown", "End"]),
];

pub fn load_config_from_path(path: &Path, announce: bool) -> ConfigLoadResult {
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

pub fn load_config() -> Config {
    load_config_from_path(&config_path(), false).config
}

pub fn style_catalog() -> StyleCatalog {
    StyleCatalog {
        // These are the complete board and piece assets shipped with the app.
        piece_sets: vec![
            "alpha".into(),
            "cburnett".into(),
            "chessbase".into(),
            "classic".into(),
            "companion".into(),
            "diagram".into(),
            "dyche".into(),
            "fresca".into(),
            "leipzig".into(),
            "merida".into(),
            "neo".into(),
        ],
        board_styles: vec![
            "brown".into(),
            "blue-marble".into(),
            "maple".into(),
            "metal".into(),
            "wood".into(),
            "slate".into(),
            "navy".into(),
            "teal".into(),
            "burgundy".into(),
            "lichess-blue".into(),
            "lichess-gray".into(),
            "green".into(),
            "linen".into(),
            "theme".into(),
        ],
    }
}

pub fn config_diagnostics(config: &Config) -> Vec<ConfigDiagnostic> {
    let catalog = style_catalog();
    let bundled_piece_sets: HashSet<&str> =
        catalog.piece_sets.iter().map(|s| s.as_str()).collect();
    let bundled_board_styles: HashSet<&str> =
        catalog.board_styles.iter().map(|s| s.as_str()).collect();
    let mut diagnostics = Vec::new();
    if let Some(name) = config.piece_set.as_deref()
        && !bundled_piece_sets.contains(name)
        && !config
            .piece_sets
            .as_ref()
            .is_some_and(|sets| sets.contains_key(name))
    {
        diagnostics.push(ConfigDiagnostic {
            category: "pieceSet".into(),
            name: Some(name.into()),
            key: None,
            message: "Piece set is not defined; using companion.".into(),
        });
    }
    if let Some(name) = config.board_style.as_deref()
        && !bundled_board_styles.contains(name)
        && !config
            .boards
            .as_ref()
            .is_some_and(|boards| boards.contains_key(name))
    {
        diagnostics.push(ConfigDiagnostic {
            category: "boardStyle".into(),
            name: Some(name.into()),
            key: None,
            message: "Board style is not defined; using maple.".into(),
        });
    }
    if let Some(path) = config.reference_database.as_deref()
        && !crate::database::is_database_dir(Path::new(path))
    {
        diagnostics.push(ConfigDiagnostic {
            category: "referenceDatabase".into(),
            name: Some(path.into()),
            key: None,
            message: "Reference database is not an accessible chess browser database.".into(),
        });
    }
    diagnostics
}

pub fn validate_style_structure(config: &Config) -> Result<(), String> {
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

pub fn write_config_file(config: &Config) -> Result<(), String> {
    write_config_file_at(&config_path(), config)
}

pub fn write_config_file_at(path: &Path, config: &Config) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {}", e))?;
    }
    let content = toml::to_string(&ConfigFile::from(config))
        .map_err(|e| format!("Failed to serialize config: {}", e))?;
    fs::write(path, content).map_err(|e| format!("Failed to write config: {}", e))?;
    Ok(())
}


/// Writes `keybindings` into the `[keybindings]` table of an existing file
/// while preserving every comment and byte of formatting it can
/// (`toml_edit` round-trip, unlike the canonical full rewrite in
/// [`write_config_file_at`]). Entries are edited in place: unchanged ones
/// are left untouched, changed ones keep their position and comments, new
/// actions are appended in sorted order and actions missing from
/// `keybindings` are removed. The shortcut editor saves on every edit, so
/// a hand-maintained table must not be reordered or stripped each time.
pub fn write_keybindings_preserving_comments(
    path: &Path,
    keybindings: HashMap<String, Vec<String>>,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }

    let content = fs::read_to_string(path).unwrap_or_default();
    let mut document = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("Failed to parse config: {e}"))?;
    if !document
        .get("keybindings")
        .is_some_and(toml_edit::Item::is_table)
    {
        document["keybindings"] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    let table = document["keybindings"]
        .as_table_mut()
        .expect("[keybindings] was just ensured to be a table");

    let removed: Vec<String> = table
        .iter()
        .map(|(action, _)| action.to_string())
        .filter(|action| !keybindings.contains_key(action))
        .collect();
    for action in removed {
        table.remove(&action);
    }

    let binding_array = |bindings: &[String]| {
        let mut values = toml_edit::Array::new();
        for binding in bindings {
            values.push(binding.as_str());
        }
        toml_edit::Value::Array(values)
    };
    let mut added: Vec<&String> = Vec::new();
    for (action, bindings) in &keybindings {
        let Some(item) = table.get_mut(action) else {
            added.push(action);
            continue;
        };
        let current: Option<Vec<&str>> = item
            .as_array()
            .and_then(|values| values.iter().map(toml_edit::Value::as_str).collect());
        if current.is_some_and(|current| current.iter().eq(bindings.iter())) {
            continue;
        }
        let mut value = binding_array(bindings);
        // The value's decor holds a trailing `# comment` on its line.
        if let Some(previous) = item.as_value() {
            *value.decor_mut() = previous.decor().clone();
        }
        *item = toml_edit::Item::Value(value);
    }
    added.sort();
    for action in added {
        table.insert(action, toml_edit::Item::Value(binding_array(&keybindings[action])));
    }

    fs::write(path, document.to_string()).map_err(|e| format!("Failed to write config: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn apply_patch_sets_only_present_fields() {
        let mut config = Config::default();
        let patch: ConfigPatch = serde_json::from_str(
            r#"{
                "fontSize": 1.1,
                "pieceSet": "merida",
                "engines": [{"name": "sf", "path": "/usr/bin/stockfish",
                             "settings": {}, "advanced": {}}],
                "favorites": ["/home/user/notes.pgn"]
            }"#,
        )
        .unwrap();
        apply_patch(&mut config, &patch);
        assert_eq!(config.font_size, Some(1.1));
        assert_eq!(config.piece_set.as_deref(), Some("merida"));
        assert_eq!(
            config.engines.as_ref().unwrap()[0].path.as_str(),
            "/usr/bin/stockfish"
        );
        assert_eq!(config.favorites, vec!["/home/user/notes.pgn".to_string()]);
        // Untouched fields keep their defaults.
        assert_eq!(config.board_style.as_deref(), Some("maple"));
        assert_eq!(config.max_depth, Some(18));
    }

    #[test]
    fn apply_patch_sets_pinned_folders() {
        let mut config = Config::default();
        assert!(config.pinned_folders.is_empty());
        let patch: ConfigPatch =
            serde_json::from_str(r#"{"pinnedFolders": ["/home/chess/openings"]}"#)
                .unwrap();
        apply_patch(&mut config, &patch);
        assert_eq!(
            config.pinned_folders,
            vec!["/home/chess/openings".to_string()]
        );
        // Absent key leaves existing pins untouched.
        let patch: ConfigPatch = serde_json::from_str(r#"{"fontSize": 0.9}"#).unwrap();
        apply_patch(&mut config, &patch);
        assert_eq!(
            config.pinned_folders,
            vec!["/home/chess/openings".to_string()]
        );
    }

    #[test]
    fn pinned_folders_round_trip_through_toml() {
        let content = "pinned_folders = [\"/home/chess/openings\"]\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        assert_eq!(
            parsed.pinned_folders,
            vec!["/home/chess/openings".to_string()]
        );
        let canonical =
            toml::to_string(&ConfigFile::from(&parsed)).expect("serialize config");
        assert!(canonical.contains("pinned_folders"));
        // Old configs without the key default to empty.
        let parsed: Config = toml::from_str::<ConfigFile>("")
            .expect("parse config")
            .into();
        assert!(parsed.pinned_folders.is_empty());
    }

    #[test]
    fn apply_patch_triple_state_clears_on_null() {
        let mut config = Config {
            light_theme: Some("solarized_light".into()),
            reference_database: Some("/db".into()),
            ..Config::default()
        };
        // JSON null clears; absent keys leave untouched.
        let patch: ConfigPatch =
            serde_json::from_str(r#"{"lightTheme": null, "fontSize": 0.9}"#).unwrap();
        apply_patch(&mut config, &patch);
        assert_eq!(config.light_theme, None);
        assert_eq!(config.reference_database.as_deref(), Some("/db"));
        assert_eq!(config.font_size, Some(0.9));
        assert_eq!(config.theme_mode.as_deref(), Some("system"));
    }

    #[test]
    fn apply_patch_triple_state_sets_value() {
        let mut config = Config::default();
        let patch: ConfigPatch = serde_json::from_str(
            r#"{
                "themeMode": "dark",
                "darkTheme": "nord",
                "referenceDatabase": "/databases/big"
            }"#,
        )
        .unwrap();
        apply_patch(&mut config, &patch);
        assert_eq!(config.theme_mode.as_deref(), Some("dark"));
        assert_eq!(config.dark_theme.as_deref(), Some("nord"));
        assert_eq!(config.reference_database.as_deref(), Some("/databases/big"));
    }

    #[test]
    fn config_patch_serializes_only_present_keys() {
        let patch = ConfigPatch {
            font_size: Some(0.95),
            light_theme: Some(None),
            ..ConfigPatch::default()
        };
        let json = serde_json::to_value(&patch).unwrap();
        let object = json.as_object().unwrap();
        assert_eq!(object.len(), 2);
        assert_eq!(object["fontSize"], serde_json::json!(0.95));
        assert!(object["lightTheme"].is_null());
    }

    fn test_config_path(label: &str) -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "cb-config-{label}-{}-{suffix}.toml",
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
            pinned_folders: Vec::new(),
            default_directory: None,
            reference_database: Some("/home/chess/masters.cbdb".into()),
            max_history: Some(100),
            font_size: Some(0.95),
            icon_size: None,
            columns: None,
            theme_mode: Some("system".into()),
            light_theme: None,
            dark_theme: None,
            themes: None,
            piece_set: Some("merida".into()),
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
            disable_stockfish_autodetect: None,
            check_for_updates: Some(false),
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
    fn config_defaults_write_eval_policy_to_never() {
        let config = Config::default();
        assert_eq!(config.write_eval_policy.as_deref(), Some("never"));
    }

    /// Config files written before the setting existed must get the default.
    #[test]
    fn update_checks_are_on_unless_turned_off() {
        let parse = |content: &str| -> Config {
            toml::from_str::<ConfigFile>(content)
                .expect("parse config")
                .into()
        };
        assert_eq!(parse("max_depth = 18\n").check_for_updates, Some(true));

        let mut config = parse("");
        let patch: ConfigPatch =
            serde_json::from_str(r#"{ "checkForUpdates": false }"#).expect("parse patch");
        apply_patch(&mut config, &patch);
        let saved = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert_eq!(parse(&saved).check_for_updates, Some(false));
    }

    #[test]
    fn config_defaults_notation_style_to_standard() {
        let config = Config::default();
        assert_eq!(
            config.game_viewer.as_ref().unwrap().notation_style,
            "standard"
        );
    }

    #[test]
    fn config_toml_round_trips_notation_style() {
        let content = "[game_viewer]\nnotation_style = \"figurine\"\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        assert_eq!(
            parsed.game_viewer.as_ref().unwrap().notation_style,
            "figurine"
        );

        let serialized = toml::to_string(&ConfigFile::from(&Config::default()))
            .expect("serialize config");
        assert!(serialized.contains("[game_viewer]"));
        assert!(serialized.contains("notation_style = \"standard\""));
    }

    #[test]
    fn config_toml_missing_notation_style_uses_default() {
        let content = "[game_viewer]\nmouse_wheel = \"prompt\"\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        let viewer = parsed.game_viewer.as_ref().unwrap();
        assert_eq!(viewer.mouse_wheel, "prompt");
        assert_eq!(viewer.notation_style, "standard");
    }

    #[test]
    fn sanitize_resets_invalid_notation_style() {
        let mut config = Config::default();
        config.game_viewer.as_mut().unwrap().notation_style = "klingon".into();
        let changed = sanitize_config(&mut config);
        assert!(changed);
        assert_eq!(
            config.game_viewer.as_ref().unwrap().notation_style,
            "standard"
        );
    }

    #[test]
    fn config_toml_round_trips_move_input() {
        let content = "[game_viewer]\nmove_input = \"cg\"\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        assert_eq!(parsed.game_viewer.as_ref().unwrap().move_input, "cg");

        let serialized = toml::to_string(&ConfigFile::from(&Config::default()))
            .expect("serialize config");
        assert!(serialized.contains("[game_viewer]"));
        assert!(serialized.contains("move_input = \"heumas\""));
    }

    #[test]
    fn config_toml_missing_move_input_uses_default() {
        let content = "[game_viewer]\nmouse_wheel = \"prompt\"\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        let viewer = parsed.game_viewer.as_ref().unwrap();
        assert_eq!(viewer.mouse_wheel, "prompt");
        assert_eq!(viewer.move_input, "heumas");
    }

    #[test]
    fn sanitize_resets_invalid_move_input() {
        let mut config = Config::default();
        config.game_viewer.as_mut().unwrap().move_input = "leela".into();
        let changed = sanitize_config(&mut config);
        assert!(changed);
        assert_eq!(config.game_viewer.as_ref().unwrap().move_input, "heumas");
    }

    #[test]
    fn config_toml_missing_board_behavior_arrows_fields_use_defaults() {
        let content = "[board_behavior]\nshow_dests = false\n";
        let parsed: Config = toml::from_str::<ConfigFile>(content)
            .expect("parse config")
            .into();
        let behavior = parsed.board_behavior.as_ref().unwrap();
        assert!(!behavior.show_dests);
        assert!(behavior.show_engine_arrows);
        assert!(behavior.show_move_annotations);
        assert_eq!(behavior.last_move_highlight, "squares");
    }

    #[test]
    fn sanitize_resets_invalid_last_move_highlight() {
        let mut config = Config::default();
        config.board_behavior.as_mut().unwrap().last_move_highlight =
            "glow".into();
        let changed = sanitize_config(&mut config);
        assert!(changed);
        assert_eq!(
            config.board_behavior.as_ref().unwrap().last_move_highlight,
            "squares"
        );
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
        assert!(parsed.board_behavior.as_ref().unwrap().show_dests);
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
        for name in ["blue-marble", "linen", "maple", "metal", "wood"] {
            assert_eq!(
                generated.boards.as_ref().unwrap()[name].background,
                result.config.boards.as_ref().unwrap()[name].background
            );
        }
        for name in [
            "slate",
            "navy",
            "teal",
            "burgundy",
            "lichess-blue",
            "lichess-gray",
            "green",
            "theme",
        ] {
            let expected = result.config.boards.as_ref().unwrap()[name].clone();
            assert!(expected.background.is_none());
            assert!(expected.light.is_some());
            assert!(expected.dark.is_some());
            assert_eq!(
                generated.boards.as_ref().unwrap()[name].light,
                expected.light
            );
            assert_eq!(
                generated.boards.as_ref().unwrap()[name].dark,
                expected.dark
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
            ("cburnett", "svg"),
            ("chessbase", "png"),
            ("classic", "png"),
            ("companion", "svg"),
            ("diagram", "png"),
            ("dyche", "png"),
            ("fresca", "svg"),
            ("leipzig", "png"),
            ("merida", "svg"),
            ("neo", "png"),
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
            ("linen", "/boards/linen.svg"),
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

        let solids = [
            ("slate", "#E2E8EE", "#5F7D95"),
            ("navy", "#D9E4F5", "#334E7A"),
            ("teal", "#D3E8E4", "#2C7A74"),
            ("burgundy", "#ECD9D9", "#78363E"),
            ("lichess-blue", "#DEE3E6", "#8CA2AD"),
            ("lichess-gray", "#E8E8E8", "#7D7D7D"),
            ("green", "#FFFFDD", "#86A666"),
            (
                "theme",
                "var(--color-bg-surface)",
                "var(--color-selection-bg)",
            ),
        ];
        for (name, light, dark) in solids {
            let board = boards.get(name).expect("bundled solid board style");
            assert!(board.background.is_none());
            assert!(board.builtin.is_none());
            assert_eq!(board.light.as_deref(), Some(light));
            assert_eq!(board.dark.as_deref(), Some(dark));
        }
    }

    #[test]
    fn config_diagnostics_accept_bundled_styles_missing_from_maps() {
        let mut config = Config {
            piece_set: Some("companion".into()),
            board_style: Some("maple".into()),
            ..Config::default()
        };
        config.piece_sets.as_mut().unwrap().clear();
        config.boards.as_mut().unwrap().clear();
        assert!(
            config_diagnostics(&config).is_empty(),
            "bundled styles must not be flagged as undefined"
        );
    }

    #[test]
    fn config_diagnostics_flag_unknown_styles() {
        let mut config = Config {
            piece_set: Some("nonexistent-piece".into()),
            board_style: Some("nonexistent-board".into()),
            ..Config::default()
        };
        config.piece_sets.as_mut().unwrap().clear();
        config.boards.as_mut().unwrap().clear();
        let diagnostics = config_diagnostics(&config);
        assert_eq!(diagnostics.len(), 2);
        assert!(diagnostics.iter().any(|d| d.category == "pieceSet"));
        assert!(diagnostics.iter().any(|d| d.category == "boardStyle"));
    }

    #[test]
    fn config_diagnostics_accept_custom_styles_in_maps() {
        let mut config = Config {
            piece_set: Some("custom-piece".into()),
            board_style: Some("custom-board".into()),
            ..Config::default()
        };
        let mut sets = HashMap::new();
        sets.insert(
            "custom-piece".into(),
            PieceSetConfig {
                builtin: None,
                wp: Some("/piece/custom-piece/wP.svg".into()),
                ..Default::default()
            },
        );
        config.piece_sets = Some(sets);
        let mut boards = HashMap::new();
        boards.insert(
            "custom-board".into(),
            BoardStyleConfig {
                builtin: None,
                background: Some("custom.png".into()),
                ..Default::default()
            },
        );
        config.boards = Some(boards);
        assert!(config_diagnostics(&config).is_empty());
    }

    #[test]
    fn merge_bundled_styles_fills_condensed_maps() {
        let mut sets = HashMap::new();
        sets.insert(
            "cburnett".into(),
            PieceSetConfig {
                builtin: Some("cburnett".into()),
                ..Default::default()
            },
        );
        let mut boards = HashMap::new();
        boards.insert(
            "brown".into(),
            BoardStyleConfig {
                builtin: Some("brown".into()),
                ..Default::default()
            },
        );
        // A condensed themes map with a user-customized bundled entry: the
        // merge must add missing bundled themes without touching it.
        let mut themes = HashMap::new();
        themes.insert(
            "nord".into(),
            HashMap::from([("color_accent".into(), "#CUSTOM".into())]),
        );
        let mut config = Config {
            piece_set: Some("companion".into()),
            board_style: Some("maple".into()),
            piece_sets: Some(sets),
            boards: Some(boards),
            themes: Some(themes),
            ..Config::default()
        };

        assert!(merge_bundled_styles(&mut config));
        assert!(config_diagnostics(&config).is_empty());

        let sets = config.piece_sets.unwrap();
        for name in [
            "cburnett",
            "alpha",
            "chessbase",
            "classic",
            "companion",
            "diagram",
            "dyche",
            "fresca",
            "leipzig",
            "merida",
            "neo",
        ] {
            assert!(sets.contains_key(name), "missing bundled piece set {name}");
        }
        let boards = config.boards.unwrap();
        for name in [
            "brown",
            "blue-marble",
            "maple",
            "metal",
            "wood",
            "slate",
            "navy",
            "teal",
            "burgundy",
            "lichess-blue",
            "lichess-gray",
            "green",
            "linen",
            "theme",
        ] {
            assert!(boards.contains_key(name), "missing bundled board {name}");
        }
        let themes = config.themes.unwrap();
        for name in [
            "nord",
            "nord_light",
            "gruvbox",
            "claude_light",
            "claude_dark",
            "solarized_light",
            "solarized_dark",
        ] {
            assert!(themes.contains_key(name), "missing bundled theme {name}");
        }
        // The pre-existing customized entry must survive the merge untouched.
        assert_eq!(
            themes["nord"].get("color_accent").map(String::as_str),
            Some("#CUSTOM")
        );
    }

    #[test]
    fn condensed_config_is_healed_and_rewritten_on_load() {
        let path = test_config_path("healed");
        fs::write(
            &path,
            "piece_set = \"companion\"\nboard_style = \"maple\"\n\n[piece_sets.cburnett]\nbuiltin = \"cburnett\"\n\n[boards.brown]\nbuiltin = \"brown\"\n",
        )
        .unwrap();
        let result = load_config_from_path(&path, false);
        assert_eq!(result.status.kind, "updated");
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[piece_sets.companion]"));
        assert!(content.contains("[boards.maple]"));
        assert!(config_diagnostics(&result.config).is_empty());
        let _ = fs::remove_file(path);
    }


    #[test]
    fn default_themes_share_the_schema() {
        let themes = Config::default().themes.expect("default themes");
        assert_eq!(themes.len(), 7);
        assert!(themes.contains_key("claude_light"));
        assert!(themes.contains_key("solarized_light"));
        assert!(themes.contains_key("nord_light"));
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
        assert_eq!(schema.len(), 50);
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
    fn keybinding_writes_edit_the_table_in_place() {
        let path = test_config_path("keybindings-in-place");
        fs::write(
            &path,
            "# my config\nfont_size = 1.1\n\n\
             [keybindings]\n\
             # navigation\n\
             \"move.advance\" = [\"ArrowRight\", \"J\"] # vim-ish\n\
             \"board.flip\" = [\"F\"]\n\
             \"game.save\" = [\"Primary+S\"]\n\
             \"stale.action\" = []\n\n\
             [game_viewer]\n\
             # keep me\n",
        )
        .unwrap();

        let bindings = HashMap::from([
            ("move.advance".to_string(), vec!["ArrowRight".to_string()]),
            ("board.flip".to_string(), vec!["F".to_string()]),
            ("game.save".to_string(), vec!["Primary+S".to_string()]),
            ("engine.toggle".to_string(), vec!["L".to_string()]),
            ("board.toggle-nav".to_string(), vec![]),
        ]);
        write_keybindings_preserving_comments(&path, bindings).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).ok();

        assert_eq!(
            written,
            "# my config\nfont_size = 1.1\n\n\
             [keybindings]\n\
             # navigation\n\
             \"move.advance\" = [\"ArrowRight\"] # vim-ish\n\
             \"board.flip\" = [\"F\"]\n\
             \"game.save\" = [\"Primary+S\"]\n\
             \"board.toggle-nav\" = []\n\
             \"engine.toggle\" = [\"L\"]\n\n\
             [game_viewer]\n\
             # keep me\n",
        );
    }

    #[test]
    fn keybinding_writes_add_a_missing_table() {
        let path = test_config_path("keybindings-missing");
        fs::write(&path, "font_size = 1.1\n").unwrap();
        let bindings = HashMap::from([("board.flip".to_string(), vec!["F".to_string()])]);
        write_keybindings_preserving_comments(&path, bindings).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).ok();

        let (config, _, _) = parse_config(&written).expect("written config parses");
        assert_eq!(config.font_size, Some(1.1));
        assert_eq!(config.keybindings["board.flip"], ["F"]);
    }

    #[test]
    fn stale_move_navigation_keybindings_gain_home_and_end() {
        let (config, _, keybindings_changed) = parse_config(
            "[keybindings]\n\"move.first\" = [\"ArrowUp\"]\n\"move.last\" = [\"ArrowDown\", \"X\"]\n",
        )
        .expect("parse stale keybindings");

        assert!(keybindings_changed);
        assert_eq!(config.keybindings["move.first"], ["ArrowUp", "Home"]);
        // Customized bindings are left alone.
        assert_eq!(config.keybindings["move.last"], ["ArrowDown", "X"]);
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

    #[test]
    fn sanitize_config_prunes_retired_stock_board_and_remaps_selection() {
        let mut boards = HashMap::new();
        boards.insert(
            "green-plastic".into(),
            bundled_board("/boards/green-plastic.png"),
        );
        let mut config = Config {
            board_style: Some("green-plastic".into()),
            boards: Some(boards),
            ..Config::default()
        };
        // Start from the full current defaults minus the retired entry's
        // slot, so the only sanitize change under test is the prune itself
        // plus the selection remap (merge finds nothing missing).
        for (name, board) in Config::default().boards.expect("default boards") {
            config
                .boards
                .as_mut()
                .unwrap()
                .entry(name)
                .or_insert(board);
        }
        assert!(sanitize_config(&mut config));
        assert!(
            !config.boards.as_ref().unwrap().contains_key("green-plastic"),
            "retired stock board must be removed"
        );
        assert_eq!(config.board_style.as_deref(), Some("maple"));
        assert!(config_diagnostics(&config).is_empty());
    }

    #[test]
    fn sanitize_config_keeps_customized_retired_board() {
        let mut boards = Config::default().boards.expect("default boards");
        boards.insert(
            "green-plastic".into(),
            BoardStyleConfig {
                background: Some("/home/user/my-green.png".into()),
                background_size: Some("cover".into()),
                ..Default::default()
            },
        );
        let mut config = Config {
            board_style: Some("green-plastic".into()),
            boards: Some(boards),
            ..Config::default()
        };
        sanitize_config(&mut config);
        // A user-customized entry under the retired name is their own custom
        // board now: the entry and the selection survive the prune.
        assert_eq!(
            config.boards.as_ref().unwrap()["green-plastic"]
                .background
                .as_deref(),
            Some("/home/user/my-green.png")
        );
        assert_eq!(config.board_style.as_deref(), Some("green-plastic"));
    }

    #[test]
    fn reference_database_round_trips_through_toml() {
        let (config, migrated, _) = parse_config(
            "reference_database = \"/home/chess/masters.cbdb\"\n",
        )
        .expect("parse reference database");
        assert!(!migrated);
        assert_eq!(
            config.reference_database.as_deref(),
            Some("/home/chess/masters.cbdb")
        );

        let canonical = toml::to_string(&ConfigFile::from(&config)).expect("serialize config");
        assert!(canonical.contains("reference_database = \"/home/chess/masters.cbdb\""));

        // Omitted on disk -> unset, never defaulted to anything else.
        let (config, _, _) = parse_config("").expect("parse empty config");
        assert_eq!(config.reference_database, None);
    }

    #[test]
    fn sanitize_config_clears_blank_reference_database() {
        let mut config = Config {
            reference_database: Some("   ".into()),
            ..Default::default()
        };
        assert!(sanitize_config(&mut config));
        assert_eq!(config.reference_database, None);

        // A path that does not currently resolve is kept, not destroyed:
        // it is reported by config_diagnostics instead.
        let mut config = Config {
            reference_database: Some("/gone/masters.cbdb".into()),
            ..Default::default()
        };
        assert!(!sanitize_config(&mut config));
        assert_eq!(
            config.reference_database.as_deref(),
            Some("/gone/masters.cbdb")
        );
    }

    #[test]
    fn config_diagnostics_flag_reference_database_problems() {
        let mut config = Config {
            reference_database: Some("/gone/masters.cbdb".into()),
            ..Default::default()
        };
        let diagnostics = config_diagnostics(&config);
        assert!(diagnostics.iter().any(|d| d.category == "referenceDatabase"));

        // A directory with the database file pair passes.
        let root = std::env::temp_dir().join(format!(
            "cbdb-config-ref-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("games.dat"), b"").unwrap();
        std::fs::write(root.join("games.idx"), b"").unwrap();
        config.reference_database = Some(root.to_string_lossy().into_owned());
        let diagnostics = config_diagnostics(&config);
        assert!(!diagnostics.iter().any(|d| d.category == "referenceDatabase"));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn style_catalog_includes_bundled_board_styles() {
        assert_eq!(
            style_catalog().board_styles,
            vec![
                "brown",
                "blue-marble",
                "maple",
                "metal",
                "wood",
                "slate",
                "navy",
                "teal",
                "burgundy",
                "lichess-blue",
                "lichess-gray",
                "green",
                "linen",
                "theme",
            ]
        );
        assert_eq!(
            style_catalog().piece_sets,
            vec![
                "alpha",
                "cburnett",
                "chessbase",
                "classic",
                "companion",
                "diagram",
                "dyche",
                "fresca",
                "leipzig",
                "merida",
                "neo",
            ]
        );
    }
}
