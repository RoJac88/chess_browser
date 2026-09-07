use serde::Serialize;

use tauri_specta::Event;
use crate::AppState;

#[derive(Serialize, serde::Deserialize, Clone, specta::Type)]
pub struct BoardStateEntry {
    pub title: String,
    pub fen: String,
}

#[derive(Serialize, specta::Type)]
pub struct BoardStateInfo {
    pub label: String,
    pub title: String,
    pub fen: String,
}

#[tauri::command]
#[specta::specta]
pub fn set_board_state(
    label: String,
    title: String,
    fen: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) {
    state
        .board_states
        .lock()
        .unwrap()
        .insert(label, BoardStateEntry { title, fen });
    let _ = crate::events::BoardStatesChanged(()).emit(&app);
}

#[tauri::command]
#[specta::specta]
pub fn remove_board_state(label: String, state: tauri::State<'_, AppState>, app: tauri::AppHandle) {
    state.board_states.lock().unwrap().remove(&label);
    let _ = crate::events::BoardStatesChanged(()).emit(&app);
}

#[tauri::command]
#[specta::specta]
pub fn list_board_states(state: tauri::State<'_, AppState>) -> Vec<BoardStateInfo> {
    state
        .board_states
        .lock()
        .unwrap()
        .iter()
        .map(|(label, entry)| BoardStateInfo {
            label: label.clone(),
            title: entry.title.clone(),
            fen: entry.fen.clone(),
        })
        .collect()
}
