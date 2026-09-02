# DEVIATIONS from chessground

Baseline: `@lichess-org/chessground` 10.1.1. Everything not listed here is an
intentional match (config naming, defaults, visual behavior). This component
is a clean-room SolidJS reimplementation — no chessground code is used.

## Product additions (not in chessground)

| Addition | Notes |
| --- | --- |
| `inputMode: "cg" \| "heumas"` | Selects the input interpretation. `cg` mirrors chessground; `heumas` runs the suggester state machine. |
| `heumas: HeumasConfig` | `suggest` (ranked best-first, empty = no-op), `maxSuggestions` (default 5), `holdThresholdMs` (default 150). The component holds no rules or engine — suggestions are applied optimistically as move intents. |
| `events.promotion(orig, dest)` | Called **instead of** `events.move` when a pawn move reaches its last rank (chessground leaves promotion handling entirely to the host with no dedicated hook). |
| `moveUci` | Config-driven programmatic move (e.g. `"e2e4"`, `"e7e8q"`) with animation — chessground's `api.move()` equivalent, but prop-driven. Also available imperatively as `BoardApi.move(orig, dest, promotion?)`. |
| `assets: AssetsConfig` | Config-driven piece/board theming applied as CSS custom properties (`--scg-piece-wK`, `--scg-board-bg`, ...). Chessground themes are CSS-only. |
| `BoardApi` via `ref` prop | `set(config)`, `getFen()`, `move(orig, dest, promotion?)`, `cycleNext()`, `cancelMove()`, `reset()`. Touch devices have no right-click: hosts wire `cycleNext()` to their own UI (the touch gesture itself is deliberately not invented). `reset()` re-syncs the board to the current `config.fen` and clears gestures/optimistic drift (chessground `api.set({ fen })` parity for restore flows). |
| `events.select(square \| undefined)` | Fires on **every** selection change including deselection; chessground only fires on selection. |

## Behavioral deviations

- **Right-click in heumas mode**: shared with drawing — while idle a right-click
  draws (same as cg), and during a hold-preview right-click cycles suggestions.
  The native context menu is prevented for the whole mode regardless of
  `disableContextMenu`. `disableContextMenu: false` must be honored in cg mode
  (heumas needs right-click, so the two interact — hosts enabling both modes
  should leave `disableContextMenu` false).
- **Escape** deselects (cg) and cancels previews (heumas). Chessground leaves
  keyboard handling to the host.
- **`getFen()` / `writeFen()`** return only the piece-placement field
  (chessground parity); turn, castling, en-passant and counters are host-owned.
  The value reflects the board's *optimistic* state, which can lead the
  host-synced `fen` prop until the echo arrives.
- **`BoardApi.set()`** overlays the internal config; the next reactive update
  of `props.config` wins. Chessground's `api.set` mutates its state directly.
- **Drag bounds** are captured at drag start and frozen for the gesture; a
  board resize applies from the next drag (chessground re-measures on resize
  events).
- **`touch-action: none`** is set on the board (drag-first UX). Chessground
  instead offers `blockTouchScroll`.
- **`isTrusted` events are not checked** — equivalent to chessground's
  `trustAllEvents: true` always on.
- **Promotion flow**: the pawn move is applied optimistically (shown on the
  promotion square) and `events.promotion` replaces `events.move` until the
  host plays the real move through `fen`/`moveUci`.

## Rendering architecture (intentionally different)

- Plain `div`s with `scg-*` classes (`scg-square`, `scg-piece`, `scg-wrap`,
  `scg-board`) instead of chessground's `<square>`/`<piece>`/`<cg-board>`
  custom elements; piece classes (`scg-piece <color> <role>`) mirror
  chessground's so host CSS override patterns port over.
- All DOM updates are owned by Solid's fine-grained reactivity (stores,
  `<For>`/`<Index>`, `createEffect`); pieces are keyed by a stable internal
  identity (`reconcile key: 'id'`) instead of chessground's keyed diff.
- Animation uses the Web Animations API (FLIP-style from→to transforms);
  chessground drives a requestAnimationFrame loop. Capture ghosts match
  chessground's CSS (`opacity: 0.5`, `z-index: 1`): click-move and
  programmatic captures ghost out, drag-drop captures are removed instantly.

## Promotion & en passant (chessground-parity semantics)

Neither implementation holds rules; both rely on the host. Verified against
chessground 10.1.1's source and pinned by `tests/rulesInterop.test.tsx`.

**Promotion**

- When a pawn move reaches its last rank, the board applies the move
  optimistically (the **pawn** is shown on the promotion square) and fires
  `events.promotion(orig, dest)` **instead of** `events.move`. Chessground
  fires `events.move` and leaves everything else to the host; lichess shows
  its dialog and plays the real move afterwards — our contract is the
  dedicated-hook version of the same flow (it matches this repo's existing
  chessground wrapper). If `events.promotion` is not set, the move is emitted
  via `events.move` as usual.
- The host then plays the real move (a `fen` echo with the promoted piece, or
  `moveUci`/`BoardApi.move` with a promotion): the pawn element is replaced by
  the promoted piece, and with animation on the replaced pawn ghosts out at
  the promotion square beneath the new piece (chessground `fadings` parity).
  Works for both colors (rank 8 and rank 1) and on every input path (click,
  drag, tap, programmatic).

**En passant**

- No special handling, matching chessground: capturing en passant moves the
  pawn onto the empty target square; the *captured* pawn is not adjacent to
  the destination, so `meta.captured` is `undefined` and the captured pawn
  **lingers on the board** until the host echoes the post-move `fen` (without
  an echo it never disappears — chessground identical).
- On the echo, the position diff removes the captured pawn; with animation on
  it ghosts out **at its own square** (chessground fadings are keyed by the
  piece's square, never the destination), while the capturing pawn keeps its
  DOM node through the update.
- Press classification is rule-agnostic: the en-passant target square
  (supplied by the host in `movable.dests`) classifies as a square query /
  legal destination like any other.

## FEN interop notes

- `read` accepts chessground's `"start"` shorthand.
- `~` (crazyhouse promoted) markers are tolerated but dropped (no promoted
  flag on `Piece`); `[` opens a holdings block and truncates the placement
  (chessground parity).
- Junk input is ignored where chessground would accept broken pieces (e.g. a
  `9` run or unknown letters) — ours is stricter by accident, never looser.

## Drawable (subset port)

Right-click drag draws an arrow, right-click click draws a circle; re-drawing
the same endpoints erases (re-colors when the brush differs). Brushes are
chessground's green/red/blue/yellow with their colors/opacity/lineWidth, plus
chessground's modifier mapping (shift/ctrl+right → red, alt/meta → blue, both →
yellow). The layer renders as a pointer-transparent SVG at chessground's 0.6
opacity, above static pieces and below the dragged piece. `shapes` are
host-owned via `config.drawable.shapes`; completed gestures emit the merged
list through `onChange` and keep local visual precedence until the host echoes
them via the config (a host that never echoes still sees the drawn shapes
render — chessground keeps internal state the same way). The override yields
to any change in the host shapes' *content*, not just reference swaps: the
config sync reconciles arrays in place, so reference-only tracking would let a
stale override shadow every later host update (e.g. per-move drawings).

Differences from chessground's drawable:

- **Subset only**: no `label`, no `below` plane, no `pendingErase` dimming, no
  arrow-shortening for multi-arrow collisions, no snap-to-valid-move.
- **`customSvg` without options**: chessground's `customSvg: { html, center? }`
  is a plain string here, always anchored to the shape's origin square (no
  `dest`/`label` centering). Rendering follows chessground's custom-svg
  convention — the fragment is authored in a 0–100 box mapped onto the square
  (`<g transform>` to the square's top-left corner wrapping an
  `<svg width="1" height="1" viewBox="0 0 100 100">` with `overflow: visible`)
  — but shares the single shapes SVG instead of chessground's separate
  `cg-custom-svgs` layer (a third `scg-custom-shapes` group paints above
  arrows/circles; the layer's overflow is visible so content can poke outside
  squares and the board edge). A shape with `customSvg` and no `brush`
  renders the fragment instead of an arrow/circle; gestures still treat it
  like any user shape (same-endpoints redraw erases it).
- **`visible` defaults to `true`** (chessground defaults to `false`); with
  config-driven shapes, a host that passes shapes wants them rendered.
- **Gestures share the right button across modes**: in cg mode a right-click
  always draws; in heumas mode it draws while idle and cycles suggestions
  during a hold-preview; viewOnly never draws. Rendering is unaffected by mode.
- `shape.color`/`shape.opacity`/`shape.lineWidth` overrides apply, but
  arrowheads are per-brush markers — a shape without `brush` (pure `color`)
  renders without an arrowhead.

### Product additions (not in chessground's drawable)

- **`autoShapes`**: chessground's separate render list, ported as
  `drawable.autoShapes` — host-owned shapes (previous-move and engine
  suggestion arrows) painted beneath the user's annotation group at full
  opacity (the user group carries the 0.6 layer dimming). Gestures cannot
  erase or recolor them and they never flow through `onChange`, so hosts can
  feed engine output without polluting persisted PGN drawings.
- **`lastMove` and `engine` brushes**: semantic brushes beyond chessground's
  color palette. `engine` is dashed (thinner stroke) to read as
  machine-generated; per-suggestion opacity ramping is host-side (per-shape
  `opacity` overrides).
- **CSS-variable colors**: every brush default color is a
  `var(--scg-brush-<name>, <hex>)` reference (`--scg-brush-green`, ...,
  `--scg-brush-last-move`, `--scg-brush-engine`), so hosts retheme arrows and
  circles from CSS. `drawable.brushes` supplies per-brush programmatic
  overrides (and can register new brushes — markers are generated per brush).
  Colors render as inline styles because SVG presentation attributes cannot
  hold `var()`.

## Chessground config fields not ported

`coordinatesOnSquares`, `ranksPosition`, `addPieceZIndex`,
`addDimensionsCssVarsTo`, `blockTouchScroll`, `touchIgnoreRadius`,
`trustAllEvents`, `jsHover`, `highlight.custom`, `movable.rookCastle`,
`movable.events.afterNewPiece`, `draggable.autoDistance`,
`draggable.snapToDraggable`, the `premovable`/`predroppable` groups, and the
`events.dropNewPiece`/`events.insert` hooks. Crazyhouse `~` promoted markers
are ignored when reading FENs.

## Deferred (locked in the contract, unimplemented in v1)

- **Premoves/predrops**: `MoveMetadata.premove`/`predrop` are always `false`;
  no queueing/validation yet.
