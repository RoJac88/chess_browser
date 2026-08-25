# Fix: game keybindings swallow typing inside inputs (edit-comment dialog etc.)

## Root cause

`ActionProvider`'s global window keydown handler (`cb-gui/src/actions.tsx:563-591`,
post-space-fix line numbers ~564-592) has no concept of editable targets. When the
EditMoveDialog opens, Kobalte's `Modal` autofocuses its first focusable element — the
comment `<textarea>` (EditMoveDialog.tsx:276-282, Modal.tsx:14-33). Every keystroke then
matches *unguarded* registrations whose run functions may no-op but whose default
`preventDefault` swallows the character and fires side effects (board flips, engine
toggles...):

Unguarded GameViewer registrations with letter/space/default bindings:
- `move.insert-engine-move` (Space) — GameViewer.tsx:1064
- `game.play-pause` (P) — 1177, `game.edit-metadata` (F2) — 1178
- `engine.toggle` (L) — 1147, `engine.increase-lines` (+/=) / `decrease-lines` (-) — 1145-1146
- `board.flip` (F) — 1274, `board.toggle-drawings` (D) — 1281, `board.toggle-nav` (N) — 1285
- `game.toggle-clocks-*`, `move.promote-pawn`, `move.jump-to-ply`, `move.insert-mainline/-variation`, engine pane actions — various, all unguarded

Registrations that DO have guards (`when: shortcutsAllowed`, e.g. move.first/last,
game.save/copy/paste) are skipped correctly — which is why only some keys vanish.

Same bug class exists elsewhere (e.g. typing `j` in an input nested inside `.entry-list`
triggers `explorer.select-next`). Components that intentionally need keys inside inputs
already use target-scoped `when` + `preventDefault: false`:
- LabeledTextField.tsx:33-38 (`name-dialog.submit`, `when: e.target === input`)
- AddressBar.tsx:29-37 (`address.navigate`, `when` checks `.address-bar__input`)
- EntityList.tsx:180-185 (`entity-search.submit`, `when: e.target === searchInputRef`)
But those keys can still be swallowed by other unguarded actions on the same keystroke.

Escape-to-close is NOT affected by this fix path: `Modal` uses Kobalte dialog native
Escape handling (`onOpenChange`, Modal.tsx:18-21), bypassing ActionProvider entirely.

## Change (central default-deny policy + explicit opt-in)

### 1. `cb-gui/src/actions.tsx`

a) Extend `Registration` (~line 427):
```ts
interface Registration {
	id: ActionId;
	when?: (event: KeyboardEvent | Event) => boolean;
	run: (context?: unknown) => void;
	preventDefault?: boolean;
	/** Fire even while the event target is an editable element. */
	allowInEditable?: boolean;
}
```

b) Add helper near `normalizeTrigger`:
```ts
function isEditableTarget(target: EventTarget | null): boolean {
	if (!(target instanceof HTMLElement)) return false;
	if (target.isContentEditable) return true;
	return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}
```
(INPUT covers text/number/checkbox inputs — e.g. NumberInput fields and the clock
context-menu checkboxes at GameViewer.tsx:1457+, so Space/arrows stay native there.)

c) In `handleKeyDown`, compute `const editable = isEditableTarget(event.target);` once
and add `(editable && !registration.allowInEditable)` to the skip condition in the
registration loop. Programmatic `dispatchAction` (button clicks) is untouched.

### 2. Opt-in exactly the five actions that must fire inside editable elements

Add `allowInEditable: true` to:
| Registration | File:Line | Binding |
|---|---|---|
| `move-edit.save` | EditMoveDialog.tsx:222 | Primary+Enter from comment textarea |
| `game.save-confirm` | SaveGameDialog.tsx:91 | Primary+Enter from save-dialog text/number fields |
| `name-dialog.submit` | LabeledTextField.tsx:33 | Enter in labeled field |
| `address.navigate` | AddressBar.tsx:29 | Enter in address bar |
| `entity-search.submit` | EntityList.tsx:180 | Enter in entity search |

All five already have precise target-scoped `when` guards, so opting them in cannot leak
keystrokes to unrelated instances.

No opt-ins for: `dialog.confirm/cancel/discard` (button-only dialogs, Escape handled
natively by Kobalte Modal; bindings empty by default), `context-menu.dismiss`,
`annotations.clear.confirm` (checkbox-only dialog), `app.toggle-keybindings` (F1 while
typing should not fire — desired behavior change).

## Resulting behavior

- Inside any input/textarea/select/contenteditable: characters type normally, Space/
  arrows/backspace behave natively, zero game actions fire or get preventDefault-ed.
- Ctrl+Enter still saves the comment/save dialogs; Enter still submits address bar,
  entity search, and name fields.
- With no editable element focused, every binding behaves exactly as before.

## Verification

1. `pnpm -C cb-gui exec biome check --write .` then `pnpm -C cb-gui check`
   (tsc --noEmit + biome must be clean).
2. Manual smoke test:
   - Open Edit comment dialog, type `fdnlp jk+- <arrows> <space> F2` → text lands verbatim,
     board doesn't flip, engine doesn't toggle; Ctrl+Enter saves; Escape closes.
   - Same quick check in Save game dialog fields.
   - Address bar: type path + Enter navigates. Database search: Enter focuses results.
   - Viewer with body focus: F/D/N/L/P/Space/arrows still work as before.
