# solid-chessboard

SolidJS chess board component — a clean-room replacement for lichess's
[chessground](https://github.com/lichess-org/chessground) (GPL-3.0), which
cannot be used in a closed-source product.

Design rules (see `AGENTS.md`):

- Match chessground's config shape, prop names, and visual/interaction
  behavior as closely as possible, except where noted — every deviation is
  documented in [DEVIATIONS.md](./DEVIATIONS.md).
- All updates go through Solid's fine-grained reactivity (`createStore`,
  `<For>`/`<Index>`, `createEffect`). No custom virtual-DOM diffing, no manual
  DOM patching.
- No chess rule logic lives here: the host app provides legal destinations,
  check state, etc.; the board only renders and emits move intents. Promotion
  and en passant follow chessground's host-driven semantics — see
  [DEVIATIONS.md](./DEVIATIONS.md).
- Reuses the host app's existing board/piece image assets.

## Status

**Phase 8 — API hardening, tests, docs.** The public surface is stable: the
imperative `ref` handle now covers `set(config)` (imperative patch,
props-win-on-next-update), `getFen()` (optimistic placement field,
chessground `fen.write` parity), `move(orig, dest, promotion?)` (applies and
animates, like `moveUci`), `cycleNext()` and `cancelMove()`. Every
intentional deviation from chessground is documented in
[DEVIATIONS.md](./DEVIATIONS.md), and [INTEGRATION.md](./INTEGRATION.md)
shows how to replace the mock suggester with a Rust-backed engine
(`chess_browser_core` via WASM or Tauri) with zero component changes.

**Phases 5–6 — Heumas suggester interface + input mode.** On top of Phases
0–4 (contract, rendering, cg selection/click-moves/drag & drop, last-move/
check highlights, FLIP animation, `moveUci`), the heumas data layer
(`HeumasQuery`/`HeumasSuggestion`/`HeumasSuggester`/`HeumasConfig`, mock
suggester) and the heumas gesture state machine are implemented — see the
"Heumas mode" section below.

**Phase 7 — mode switching.** `inputMode` is fully reactive: switching between
cg and heumas at runtime discards any leftover gesture state — selection,
heumas previews, armed drags, and pending hold timers — and restores each
mode's native behavior (e.g. right-click prevention only applies in heumas
mode). Verified by a dedicated suite (`tests/modeSwitch.test.tsx`); the
programmatic reset deliberately does not emit `events.select`.

**Deferred:** premoves are part of the locked contract but unimplemented in v1.
Drawable annotations (SVG arrows/circles, right-click gestures) are
implemented as a chessground-parity subset — see [DEVIATIONS.md](./DEVIATIONS.md)
for the exact scope.

Phase 4 behavior highlights:

- **Animation**: when the position is replaced programmatically (`fen` change —
  opponent move, PGN navigation), pieces animate from their old to new squares
  via the Web Animations API. Piece DOM nodes are keyed by a stable internal
  identity (reconcile `key: 'id'`), so moved pieces animate instead of being
  recreated; local click-move and programmatic captures ghost out at half
  opacity beneath the capturing piece and are removed when the animation
  completes, while drag-drop captures are removed instantly (chessground
  parity); instant removal also applies everywhere when animation is off. Durations
  below 70ms or `animation.enabled: false` disable animation entirely
  (chessground parity). Rapid successive updates cancel in-flight animations
  and leave no orphan nodes. Local click-click moves animate once (the `fen`
  echo afterwards is an identity diff and does not re-animate); drag drops snap
  without animation.
- **`moveUci`**: set to UCI notation (e.g. `"e2e4"`, `"e7e8q"`) to apply and
  animate a programmatic move; the promotion suffix swaps the piece role.
- **Escape** deselects in cg mode; `events.select` fires on every selection
  change, with `undefined` on deselection.

## Heumas mode

With `inputMode: "heumas"` and a `heumas: { suggest }` config, the board runs
a three-state gesture machine (`IDLE → PRESSED → TAP | HOLD_PREVIEW`):

- **Tap** (release before `heumas.holdThresholdMs`, default 150ms): plays the
  best suggestion instantly — `suggest(query, { fen, turnColor })[0]` is
  applied and emitted as `events.move`. No preview is shown.
- **Hold** (press longer than the threshold): the ranked suggestion list is
  cached (capped by `heumas.maxSuggestions`, default 5) and the *counterpart*
  of the press is highlighted — for a piece press, the proposed destination
  (`heumas-dest`) with the pressed piece lifted (`heumas-lifted`); for a
  target-square press, the suggested source piece (`heumas-source`) plus the
  pressed square as the confirmed destination. cg dest dots are not shown in
  heumas mode.
- **Right-click** during the preview cycles through suggestions
  (`preventDefault` is enforced for the whole mode). **Release** confirms the
  current suggestion. **Escape** cancels. **Moving past
  `draggable.distance`** discards heumas for the gesture and falls back to
  plain cg drag & drop from the pressed square — drag always wins.
- An empty suggestion list degrades the gesture to a no-op/deselect.
- Switching `inputMode` or a `fen` change mid-gesture discards leftovers.

Queries are `{ kind: "piece" | "square"; square }`; suggestions are ranked
best-first `{ orig, dest }[]` (empty = no suggestion). The component applies
suggestions optimistically and emits move intents — it holds no rules and no
engine. Swap the bundled `createMockSuggester` (captures-first deterministic
ranking, tests/demos only) for a Rust-backed suggester via Tauri/WASM without
any component changes.

**Touch devices** have no right-click: wire the imperative `ref` handle's
`api.cycleNext()` to any host UI (the demo shows an on-screen "Cycle
suggestion" button) — the touch gesture itself is a product-owner decision
and is deliberately not invented here.

## Usage

```tsx
import { Board } from "solid-chessboard";
import "solid-chessboard/css";

<Board config={config} />
```

Run the demo with `pnpm install && pnpm dev` (Vite, `demo/`).

## Config

The full contract is `BoardConfig` in `src/types.ts`, modeled on chessground's
`Config`. Every field except `fen` is optional; defaults live in
`src/defaults.ts` and match chessground's internal defaults.

| Field | Type | Default | Notes |
| --- | --- | --- | --- |
| `fen` | `string` | — (required) | Position to render. |
| `orientation` | `"white" \| "black"` | `"white"` | Side at the bottom. |
| `turnColor` | `"white" \| "black"` | `"white"` | Side to move. |
| `viewOnly` | `boolean` | `false` | No input bindings. |
| `coordinates` | `boolean` | `true` | File/rank labels. |
| `disableContextMenu` | `boolean` | `false` | Must be `false` in heumas mode (right-click is used there). |
| `highlight` | `{ lastMove?, check? }` | both `true` | Square highlight toggles. |
| `animation` | `{ enabled?, duration? }` | `{ true, 200 }` | Durations below 70ms disable animation (chessground parity). |
| `movable` | `{ free?, color?, dests?, showDests?, events? }` | `{ false, —, —, true }` | `dests` is `Map<Square, Square[]>` supplied by the host (no rule logic here). |
| `draggable` | `{ enabled?, distance?, showGhost?, deleteOnDropOff? }` | `{ true, 3, true, false }` | `distance` in px before a press becomes a drag. |
| `selectable` | `{ enabled? }` | `{ true }` | Click-click moves; disable to enforce dragging. |
| `lastMove` | `[Square, Square]?` | — | Highlighted squares. |
| `check` | `Color \| boolean` | — | `true` resolves to `turnColor`. |
| `inputMode` | `"cg" \| "heumas"` | `"cg"` | Selects the input handling mode. |
| `heumas` | `unknown` | — | Opaque until Phase 5 types `HeumasConfig`. |
| `autoCastle` | `boolean` | `true` | Complete castling by moving the rook. |
| `moveUci` | `string` | — | Programmatic move, e.g. `"e2e4"`, `"e7e8q"`. |
| `drawable` | `{ enabled?, visible?, shapes?, autoShapes?, brushes?, onChange? }` | — | Vector annotations (`DrawShape[]`); `autoShapes` are host-owned non-interactive shapes (see below), `brushes` overrides brush colors/widths. |
| `assets` | `AssetsConfig` | `{}` | Piece/board image sources (see below). |
| `events` | `{ move?, select?, change?, promotion? }` | — | `move(orig, dest, { premove, predrop, captured? })`; `select` fires with the square on selection and `undefined` on deselection. |

Events and interaction (`movable`, `draggable`, `drawable`, `moveUci`) are
part of the locked contract but are implemented in later phases.

## Reactivity contract

`<Board>` normalizes `props.config` into an internal Solid store via
`createConfigStore` (`src/configStore.ts`), diffing with `reconcile` so
unchanged branches keep their identity and consumers update fine-grained.

- **All fields are reactive** when the host passes a reactive config:
  - a Solid store proxy (`createStore` on the host side),
  - a signal-backed accessor (`<Board config={cfg()} />` compiles to a
    tracked getter),
  - or by replacing the whole `config` object reference.
- A **plain object mutated in place is read once** at mount; mutating it later
  is not observed.
- Because the store is fine-grained, every individual field (including nested
  ones like `movable.dests`) can change independently without affecting the
  rest.

## Assets

`config.assets` (`AssetsConfig`) supplies image sources; the component applies
them as CSS custom properties (`--scg-piece-wK`, ..., `--scg-board-bg`) so
theming stays in CSS. Defaults follow the host's public asset conventions:

- pieces: `/piece/<set>/<color-initial><piece-letter>.<ext>` (e.g.
  `/piece/merida/wK.svg`)
- board background: `/boards/<name>.<ext>` (e.g. `/boards/wood.jpg`)

Piece markup uses `<div class="scg-piece <color> <role>" data-square="...">`
so host CSS can target individual pieces, mirroring the existing
`boardStyles.ts` override pattern used with chessground. Squares render as
`<div class="scg-square" data-square="...">`.

## Brushes, arrows and circles

Right-click drag draws an arrow and right-click click draws a circle
(chessground parity) with the brush picked by modifiers (green / shift or
ctrl → red / alt or meta → blue / both → yellow). Colors resolve in this
order:

1. per-shape `DrawShape.color`,
2. host overrides via `config.drawable.brushes` (`Partial<DrawBrush>` per
   brush name; unknown names become new brushes),
3. CSS custom property `--scg-brush-<name>` set by the host at any ancestor
   element,
4. the built-in default.

| Brush | Default color | Notes |
| --- | --- | --- |
| `green` / `red` / `blue` / `yellow` | `#15781B` / `#882020` / `#003088` / `#e68f00` | chessground's annotation palette (`%csl`/`%cal`). |
| `lastMove` | `#8B5CF6` | Previous-move arrow. Solid, slightly thinner than the annotation brushes. |
| `engine` | `#0092CC` | Engine suggestion arrows. Dashed, thinner; the host layers a per-suggestion opacity ramp. |

`config.drawable.autoShapes` renders host-owned shapes (previous-move and
engine arrows) beneath the user's annotation layer at full opacity. They are
not editable by drawing gestures and never emitted through `onChange` — hosts
compose them from their own state (engine lines, move history) each turn.

A `DrawShape` with `customSvg` (and no `brush`) renders an inline SVG fragment
instead of an arrow/circle, painted above both shape groups. The fragment is
authored in a 0–100 local box mapped onto the shape's origin square
(chessground's custom-svg convention; content may poke outside the square),
which is how hosts draw positioned markers such as NAG badges:

```ts
drawable: {
  autoShapes: [
    { orig: "e4", customSvg: '<circle cx="50" cy="50" r="50" fill="#22ac38"/>' },
  ],
}
```

## Development

```sh
pnpm install
pnpm dev      # demo app (demo/)
pnpm check    # tsc --noEmit && biome check . — zero errors/warnings gate
pnpm build    # production build of the demo
```
