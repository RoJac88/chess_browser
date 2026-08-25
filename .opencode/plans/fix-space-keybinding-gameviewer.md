# Fix: Space keybinding has no effect in GameViewer

## Root cause

The `move.insert-engine-move` action (default binding `"Space"`, set in
`cb-gui/src-tauri/src/dto.rs:954`) can never fire because of a key-normalization
mismatch in `cb-gui/src/actions.tsx`:

- Binding side: `normalizeBinding("Space")` -> `normalizedKey("Space")` passes
  the multi-char string through, so the trigger map is keyed by `"Space"`
  (actions.tsx:498-508).
- Event side: pressing spacebar yields `event.key === " "` (single space
  character). `normalizeTrigger` calls `normalizedKey(" ")`, which hits the
  `key.length === 1` branch and returns `" ".toUpperCase()` = `" "`
  (actions.tsx:451-457, 470).
- Result: lookup is `triggerMap.get(" ")` against a map keyed by `"Space"` ->
  silent miss, no error, no `preventDefault`.

All other default bindings use multi-char `event.key` names (`ArrowRight`,
`Enter`, `Escape`, `F1`, letters) that pass through verbatim, so only Space is
broken.

The action wiring itself is fine: GameViewer registers
`move.insert-engine-move` -> `insertEngineMove("prompt")`
(GameViewer.tsx:1064-1067, 580), which guards on engine open/running/fen-match
and inserts the best PV move. It just never gets dispatched.

## Change

One-line addition in `normalizedKey()` (`cb-gui/src/actions.tsx:451`),
following the existing alias pattern (`Plus`, `Equals`, `Minus`):

```ts
function normalizedKey(key: string): string {
	if (key === "Plus") return "+";
	if (key === "Equals") return "=";
	if (key === "Minus") return "-";
	if (key === " ") return "Space";
	if (key.length === 1) return key.toUpperCase();
	return key;
}
```

Normalizes both directions symmetrically: event-side `" "` -> `"Space"` matches
the stored `"Space"` binding; stored bindings unaffected; a literal `" "` in a
user's config.toml would also resolve to `"Space"`.

## Verification

1. `pnpm -C cb-gui check` (tsc + biome must be clean; run
   `pnpm -C cb-gui exec biome check --write .` first if formatting needed).
2. Manual: launch app, open engine on a position, press Space in game viewer ->
   best engine move inserted as mainline (or insert dialog when children exist).

## Out of scope (noted)

- ActionProvider has no input-focus guard (typing Space/"f"/"j" etc. inside an
  input would still dispatch actions); pre-existing behavior affecting all
  bindings equally.
