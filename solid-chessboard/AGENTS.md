We are building a chess board UI component in SolidJS, as a replacement for lichess's chessground (GPL-3.0), which we cannot use in a closed-source product.

This library is now the board component used by `chess_browser_gui` — the
chessground dependency has been fully removed from the app (the GUI's
`GameViewer/Chessboard.tsx` is a thin props→`BoardConfig` mapper over
`<Board>`; theming flows through the CSS custom properties documented in
`src/types.ts` `AssetsConfig`).

The GUI consumes this package via `link:../solid-chessboard` (a live symlink,
not pnpm's `file:` hardlink clone — the clone froze new/renamed files at
install time and caused stale-module debugging sessions). The package exposes
two entries: `.` (the full component barrel) and `./core` (`src/core.ts`, a
headless re-export of chess types, FEN and square utilities with no DOM or
solid-js dependency) for hosts that need the chess vocabulary in pure-logic
modules and node tests. Editing package source requires restarting `tauri dev`
AND reloading the webview: linked files are outside vite's watch root and
module URLs are version-stable, so a live page keeps executing the previous
module objects.

Match chessground's config shape, prop names, and visual/interaction behavior as closely as possible EXCEPT where noted below. Use SolidJS fine-grained reactivity (signals, stores, <For>, createEffect) for all updates — do NOT implement a custom virtual-DOM diff or manual patch algorithm; let Solid's reactivity system own DOM updates. No chess rule logic lives in this component — it receives legal destinations, checks, etc. from the host app and only emits move intents. Board and piece image assets already exist at `../chess_browser_gui/public` — piece sets under `piece/<set>/` (12 files per set, named `wP`…`bK`), board backgrounds under `boards/`. Reuse them, do not invent new ones. The package demo mirrors the subset it needs under `demo/public/`.
