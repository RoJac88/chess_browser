# AGENTS.md

## Rust workspace

Crates: `chess_browser_core` (`chess_browser_core`), `chess_browser_cli` (`chess_browser_cli`, invoked as `chess_browser_cli`), `chess_browser_gui/src-tauri` (`chess_browser_gui`, Tauri v2; GUI binary is `chess_browser`; frontend lives in `chess_browser_gui/` on pnpm).

### Commands

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings   # CI gate: must stay at zero warnings
```

Frontend (when touching `chess_browser_gui/` TS/TSX):

```sh
pnpm -C chess_browser_gui install
pnpm -C chess_browser_gui check   # tsc --noEmit && biome check . — both must be clean
```

### Lint policy

- The clippy gate above must pass with zero warnings; workspace-level lint config lives in `[workspace.lints]` (root `Cargo.toml`) and is inherited by every crate via `[lints] workspace = true`.
- `clippy::result_large_err` is denied: keep `ChessBrowserError` small. Box any large payload (see `Position(Box<...>)` in `chess_browser_core/src/error.rs`) instead of growing the enum.
- New suppressions require a justification comment next to the `#[allow(...)]`; prefer fixing or restructuring.
- The frontend gate (`pnpm -C chess_browser_gui check`) must also stay clean: `tsc --noEmit` with zero errors and `biome check` (config in `chess_browser_gui/biome.json`) with zero errors and warnings, plus the design-token check (`pnpm -C chess_browser_gui lint:tokens`, see Design rules below). Biome is the formatter for `chess_browser_gui` TS/TSX/CSS/JSON; run `pnpm -C chess_browser_gui exec biome check --write .` before committing frontend changes. Inline `// biome-ignore` CSS/TSX suppressions follow the same justification-comment rule as `#[allow(...)]`.

## Design rules (frontend)

The GUI has one design system. The tokens are in `chess_browser_gui/src/theme.css`, the shared styles in `src/ui.css`, and the components in `src/components/ui/`; `doc/ui-ux-review.md` explains it. Build on these pieces; don't restyle them locally.

- **Type:** set `font-size` with a role token: `--text-caption` (hints, meta), `--text-body` (labels, inputs, buttons, body), `--text-heading` (section titles, large inputs), `--text-title` (dialog titles) or `--text-display`. Don't use raw px/rem/em or `--font-size-base` (the user's scale, read only by the role tokens); a larger readout is `calc()` over a role token. Fonts are `var(--font-family)`, or `var(--font-family-mono)` for FEN, PGN, paths and move chips (never for titles). Letter-spacing is `--letter-spacing-overline` (uppercase labels) or `--letter-spacing-caption`. Transitions use `--duration-fast/normal/slow`.
- **Spacing:** padding, margin and gap use `--spacing-2xs/xs/sm/md/lg/xl` (2/4/8/12/16/24px); use `calc()` over a token for multiples or negative pull-ins. Radii use `--border-radius-sm/(none)/lg/full` (2/4/8px, `full` for pills and switches). Raw `0` and `1px` hairline nudges are allowed.
- **Controls:** one height scale (`--control-height-sm/md/lg`) and one focus style. Use `TextInput`, `NumberInput`, `SelectField`, `SegmentedControl` (few options, one choice), `ToggleChips` (several choices), `CheckboxRow`/`Switch`, `Button` and `IconButton`; don't style raw `<input>`/`<button>` elements. A dialog has one filled `primary` button, its main action; `danger` is for destructive actions.
- **Forms:** wrap every labelled control in `FormField` (label, optional `hint`/`error`/trailing `action`). It links the label to the control, so don't add `aria-label` when there's a visible label. Use `Disclosure` for "Advanced" groups and `Section` (with `action` for a header button) to group fields.
- **Dialogs:** always use `Modal` with `title`, `subtitle`, `icon`, `footer` and `size` (`sm` 400 / `md` 520 / `lg` 680 / `xl` 880). Don't build headers or action bars, and don't set widths in CSS beyond `--dialog-width`. Put the body in `.dialog__body`. Mark the first input with `autofocus`, or Cancel with `data-autofocus` on confirmations. `ConfirmDialog`/`ChoiceDialog` cover yes/no and pick-one prompts.
- **Copy:** sentence case for every label, title, tab, button and menu item; proper names keep their capitals. Use `…` (U+2026) for progress text and for actions that open a dialog asking for more input (`Rename…`); chess move numbers keep `12...Nf3`. A field label never repeats its section title.
- **Exceptions:** `pnpm -C chess_browser_gui check` runs `scripts/check-design-tokens.mjs`, which enforces the type, letter-spacing, duration, spacing and radius rules above. A justified exception is a comment on its own line directly above the declaration: `/* design-tokens-ignore: <reason> */`, under the same justification rule as `#[allow(...)]`.
