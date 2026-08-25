# AGENTS.md

## Rust workspace

Crates: `core` (`chess_browser_core`), `cli` (`chess_browser`), `cb-gui/src-tauri` (`cb-gui`, Tauri v2; frontend lives in `cb-gui/` on pnpm).

### Commands

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings   # CI gate: must stay at zero warnings
```

Frontend (when touching `cb-gui/` TS/TSX):

```sh
pnpm -C cb-gui install
pnpm -C cb-gui check
```

### Lint policy

- The clippy gate above must pass with zero warnings; workspace-level lint config lives in `[workspace.lints]` (root `Cargo.toml`) and is inherited by every crate via `[lints] workspace = true`.
- `clippy::result_large_err` is denied: keep `ChessBrowserError` small. Box any large payload (see `Position(Box<...>)` in `core/src/error.rs`) instead of growing the enum.
- New suppressions require a justification comment next to the `#[allow(...)]`; prefer fixing or restructuring.
