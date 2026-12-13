# Android viability audit

Date: 2026-12-13. Baseline: commit `d756d9d` (branch `feat/engine-game-analysis`); file and line references point there.

This audit was done by reading the source and the dependency crates. It has not been cross-compiled: the machine had no Android Rust target or NDK.

**Verdict:** an Android build from this codebase is viable, but it's a port, not a recompile. The Rust core and the Tauri command layer carry over almost unchanged. Five areas need real work: window model, storage, engine, touch UI, and background tasks.

## 1. Things that stop it compiling (small fixes)

| Item | Location | Problem | Fix |
|---|---|---|---|
| `trash` 5.2.6 | `filesystem.rs:455` | Has no Android implementation (its `platform` module excludes Android), so compilation fails | Make it a non-Android dependency; on Android, delete outright or keep an app-level trash folder |
| `arboard` 3.6.1 | `clipboard.rs:48,263` | Same: no Android platform module, so compilation fails | Make it a non-Android dependency; `tauri-plugin-clipboard-manager` already supports Android for text |
| Home directory | `filesystem.rs:243`, `core/src/paths.rs` | `std::env::home_dir()` (also used by etcetera's XDG strategy) gives no usable app directory on Android, and `paths.rs` calls `.expect()` on it, so it would panic at startup | Let the GUI pass in Tauri's `app.path().app_config_dir()` / `app_data_dir()` at setup (e.g. a `OnceLock` override in `paths.rs`) |
| Capabilities | `capabilities/default.json` | Uses `desktop-schema` and window-creation permissions | Add a separate mobile capability file using the `platforms` field |
| No Android project yet | `gen/` only has schemas | | Run `tauri android init`. The `mobile_entry_point` attribute is already in `lib.rs:233` |

Already fine: the Windows-only `ext_drop` code is gated, and so are `webview2-com`/`windows`. rusqlite (bundled), zstd, ring/rustls (which `ureq` uses for the tracker feature), memmap2, fs2, rayon, tokio's process support, `tauri-plugin-opener` and `tauri-plugin-clipboard-manager` should all build with the NDK.

## 2. Multiple windows → one webview (largest frontend change)

Tauri v2 on mobile gives you one window. The good news is that the window logic is already in one place:

- **Routing is centralized.** `lib/location.ts` turns the URL into one of three views (main, database, game), and every "open a window" call goes through `webview.ts`, which has 24 callers. If `openOrFocusWindow`/`openGameWindow` push onto an in-app view stack instead of creating a `WebviewWindow`, most callers don't need to change.
- **The backend uses labels as plain strings.** The engine registry, `board_states` and window analyses are keyed by a label string the frontend sends (e.g. `engineStart(label, …)`). That works unchanged as a "view id". The only implicit tie is the `WindowEvent::Destroyed` cleanup in `lib.rs:250`, which kills the engine and cancels analyses. It needs an explicit `close_view(id)` command the frontend calls when a view is popped.
- **Close handling has to move:**
  - The per-window close handlers (unsaved changes) become route-leave guards plus Android back-button handling.
  - The quit guard on the main window (`request_exit`, `force_exit`) doesn't fit Android, where the OS ends the process rather than the user quitting.
- **Cross-window events get simpler.** `GamesChanged`, `BoardStatesChanged` and the playlist stored in `localStorage` already work inside a single webview.
- **You need a navigation design** for what desktop does with side-by-side windows (several games open at once, a database next to a game). A tab or stack switcher is the usual approach.

## 3. File storage (likely the hardest product decision)

The app assumes free access to the filesystem: the `FileExplorer` browses any path, and the backend uses `mmap`, `fs2` file locks, SQLite sidecar files, `available_space`, rename/move, and multi-file ChessBase databases (`.cbh` plus `.cbg`, `.cba` and other sibling files).

Android's scoped storage conflicts with that:

- **Android's file picker (SAF) returns `content://` URIs, not paths.** None of the backend works with those.
- **Opening a single file through the picker doesn't grant access to its sibling files,** so it can't open a ChessBase database.
- **Full path access to shared storage needs `MANAGE_EXTERNAL_STORAGE`.** That's fine for sideloaded builds, but Google Play only approves it for a narrow set of app types, and a chess database app is unlikely to qualify.

Recommendation: keep a database library in the app's private storage, where paths, mmap, locks and SQLite WAL all just work. Import by copying in through the file picker or the Android share sheet, and export through the share sheet. The `FileExplorer` would then be limited to that library folder.

## 4. External UCI engine

`UciEngine::spawn` uses `tokio::process::Command` on a user-supplied path, and Stockfish autodetection relies on `which` and desktop paths. Since Android 10, apps can't execute files from their writable data directories, so "point at an engine binary" doesn't work. The options:

1. **Ship Stockfish as `libstockfish.so`** in `jniLibs`, with `extractNativeLibs="true"`, and run it from `nativeLibraryDir`. **Recommended:** the existing UCI and analysis code stays as it is. It only needs a small Kotlin plugin to return `nativeLibraryDir`, and autodetection is replaced by "use the bundled engine".
2. **Link Stockfish into the app** and swap its stdin/stdout for channels. This is more robust but locks you to one engine. It needs `EngineProcess` (`uci.rs:38`, currently holding `Child`, `ChildStdin` and `ChildStdout` directly) and `AppState::analysis_engines` to work behind a transport trait.
3. **UCI over TCP to a desktop or server engine.** This also needs the transport trait and is a nice extra for heavy analysis.

Arbitrary engines from other apps (the old "Open Exchange" copy-and-exec approach) are effectively ruled out by the same execution rule. Making the transport a trait now pays off for both options 2 and 3.

## 5. Touch and layout

- **Chessboard: ready.** `solid-chessboard` uses pointer events with `touch-action: none`.
- **Desktop-only interactions everywhere else:**
  - right-click menus: 25 places in 12 files
  - hover styling: 60 rules in 23 files
  - HTML5 drag-and-drop: 61 places in 19 files, which is unreliable on Android WebView and is used for moving games and files
  - double-click: 10 places
  - keyboard shortcuts: 51 places
- **Each of those needs a touch equivalent:** long-press or a ⋮ button for menus, explicit Move/Copy actions instead of drag (the paste flow already covers moving games), and selection mode for tables.
- **No responsive layout.** There are only 4 `@media` rules, all in dialogs. The game viewer (board, move list, eval pane, side tabs) and the wide database tables need phone layouts with stacked panels and fewer columns. Tablets in landscape would get by with much less work.

## 6. App lifecycle and background tasks

- **Long tasks may be killed.** Imports, index rebuilds and game analysis can run for minutes, and Android kills apps in the background. Reliable long tasks need a foreground service through a Kotlin plugin; Tauri doesn't provide one.
- **Exit cleanup isn't guaranteed.** `RunEvent::Exit` cleanup (killing engines) may not run on Android. Engines should also stop when the app is paused.
- **Large databases are a memory risk.** They're fine with mmap on 64-bit devices, but rayon-parallel rebuilds on large databases need testing against phone memory limits.

## Suggested order

1. **Get it compiling:** the dependency gating and path override from section 1, then `tauri android init`. The app should then start in single-window mode with only the main view usable. This needs the `aarch64-linux-android` Rust target plus the Android SDK and NDK.
2. **Navigation:** the view stack plus the `close_view` command. After this the whole app is usable on a tablet.
3. **Storage:** private library plus import/export.
4. **Engine:** bundled Stockfish, ideally behind the transport trait.
5. **Phone UX:** responsive layouts, touch alternatives, foreground service for tasks.

Steps 1–2 are where the codebase's existing structure helps most, so they'd make a good early proof of concept.
