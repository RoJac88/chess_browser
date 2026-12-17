# UI/UX review: typography, forms and dialogs

Date: 2026-12-16. Baseline: commit `f49c551` (`master`). File and line references point there.

**Method.** I read the shared primitives (`ui.css`, `theme.css`, `components/ui/*`) and every dialog (37 files build dialogs). I tallied the CSS tokens and their uses. I also rendered five dialogs (New tracker, Filter games, New database, Delete confirmation, Add engine) in headless Chromium against a mocked Tauri IPC, in both themes, and measured computed styles. Pixel values below come from those measurements at the default font-size setting (95%).

**Verdict.** Nobody broke the design system; there isn't really one to break. The tokens exist (`--font-size-*`, `--spacing-*`), and most files use them. What's missing is a rule for which token a given role gets. So every dialog made its own call: labels at 12.0px, inputs at 12.8px, body text at 14.4px, buttons at 16.0px, the same size as dialog titles. Controls that sit next to each other come in four heights (22, 26, 28, 31px, plus 36px "action" buttons). On top of that:

- a sizing bug in how the user's font-size setting is applied,
- a layout bug in `Field` that shrinks text inputs to about 195px. This is the tiny player-name field you noticed.

Fix those two bugs, set a role-based type and control scale, and give dialogs one shell. That removes most of the inconsistency at the primitive level, before touching individual screens.

---

## 1. Bugs (verified, fix first)

| # | Problem | Location | Evidence | Fix |
|---|---|---|---|---|
| B1 | **The font-size setting is applied twice.** `html` gets `font-size: var(--font-size-base)` (0.95rem → 15.2px). Then every `rem`, including the token itself, resolves against that new root, so body text is 0.95 × 15.2 = **14.44px**. The setting scales quadratically: "75%" gives 9px body text and about 7px hints, and "120%" gives 23px. | `App.css:1-8`, `uiPreferences.ts:40-45` | Computed: `html` 15.2px, `body` 14.44px | Apply the scale once. Either keep the root at the browser default and set `--font-size-base` in px (`calc(var(--ui-scale) * 14px)`), or set only `html { font-size: calc(var(--ui-scale) * 100%) }` and define every token in `rem`. Don't do both. Map existing stored values so current users see no jump. |
| B2 | **The dark-theme modal overlay is invisible.** `rgba(#e283fc, 0.5)` is SCSS syntax, which CSS treats as invalid, so the overlay computes to transparent. Dark-mode dialogs float over an undimmed app. | `theme.css:171` | Computed `rgba(0, 0, 0, 0)` in dark, `rgba(0, 0, 0, 0.35)` in light | `--color-overlay: rgba(0, 0, 0, 0.55)` |
| B3 | **`Field` shrinks its control to intrinsic width.** `.field__row` is a flex row, and its child (`LabeledTextField`'s `.form-field`, `SelectField`) isn't set to grow. So the Name and Player username inputs render about 195px wide in a 480px dialog, selects shrink to their label ("Lichess ⌄"), and the Time controls checkbox grid collapses to one column. | `components/ui/Field.css:7-11` | Screenshots of New tracker | `.field__row > :first-child { flex: 1 1 auto; min-width: 0; }`. Keep narrow widths only where a component asks for them (e.g. `NumberInput size="numeric"`). |
| B4 | **`autofocus` doesn't work inside `Modal`.** `LabeledTextField` focuses the input in its `ref`, then Kobalte's dialog moves focus to the first tabbable element, the header's close button. That's why New tracker opens with a focus ring on **✕** and not on Name. (Add engine works because it focuses later.) | `LabeledTextField.tsx:61`, `Modal.tsx` | `document.activeElement` = `BUTTON[aria-label=Close]` | Give `Modal` an `initialFocus` prop wired to Kobalte `Content`'s `onOpenAutoFocus` (`e.preventDefault(); ref.focus()`), and drop focusing in the ref. |
| B5 | **Empty range fields show "0 – 0".** `NumberInput` given `defaultValue=""` displays `0`, so every Min/Max in Filter games reads as an active 0–0 filter and the "Min"/"Max" placeholders never show. | `ui/NumberInput.tsx`, `ui/MinMaxField.tsx` | All eight range inputs have value `"0"` with placeholder `Min`/`Max` | Pass `undefined` (or `NaN`) for an empty value to Kobalte `NumberField`, or use a plain `<input inputmode="numeric">` for optional numbers. |
| B6 | **Disabled primary button is nearly invisible.** An outlined accent button at `opacity: .4` on a dark surface, e.g. "Create" in New database before you type. | `ui.css` `.btn:disabled` | Screenshot | With filled primaries (see §3.3), disable as a muted fill plus muted text, not opacity. |

## 2. What is inconsistent, and why it reads as unprofessional

### 2.1 Type scale: five sizes 0.8px apart, and no title size

At the default setting, the tokens resolve to:

| Token | px | Used for today |
|---|---|---|
| `--font-size-2xs` | 11.2 | 23 uses: badges, table meta, Properties details |
| `--font-size-xs` | 12.0 | 35 uses: **`Field` labels**, hints, list meta |
| `--font-size-sm` | 12.8 | 85 uses: **text inputs, selects, number inputs**, checkbox labels, `FormField` labels |
| `--font-size-base` | 14.4 | 29 uses: body, section titles, tabs, context menu |
| `--font-size-lg` | 16.0 | 12 uses: **dialog titles and every default/md button** |

Problems:

- **2xs, xs and sm are perceptually the same size** (11.2 / 12.0 / 12.8). Hierarchy then falls back on color and weight, which is why forms look "grey and flat".
- **Inputs are smaller than the text around them.** Typed values (12.8px) are smaller than body copy (14.4px) and much smaller than button labels (16px). The thing the user types is the least prominent text in the dialog. `SaveGameDialog.css:35` already works around this locally (`--font-size-sm: var(--font-size-base)`), which is direct evidence the default is wrong.
- **Buttons are as large as titles.** `.btn` uses `--font-size-lg` + semibold (`ui.css:116`), the same as `.dialog__title`. In the footer, Cancel/Create outweigh the dialog's own heading.
- There is no step above `lg`. The few places that need one use ad-hoc `calc(base * 1.35)` / `* 1.5`.
- Four raw sizes bypass the scale (`App.css:97` 48px, `CircularTimer.css:26` 12px, `Chessboard.css:9` 10px, `LoadingState.css:12` 1.1rem).

### 2.2 Control sizing: four heights, three focus styles

| Control | Height | Font | Focus style |
|---|---|---|---|
| `.text-input` | 26px (`--input-height`) | 12.8 | box-shadow ring |
| `.select-field__trigger` | 31px | 12.8 | box-shadow ring + accent border |
| `.ui-number-input input` | 28px, **47px wide** by default | 12.8, centered | `outline` + offset |
| `.btn` | 30px | **16.0 semibold** | box-shadow ring |
| `.btn--sm` | 22px | 12.8 | ring |
| `.field__action-button` | 36px | 16.0 | ring |
| `.filter-dialog__clear-btn` | forced to 26px | 16.0 | ring |

Any row mixing these (Provider select next to a text input, Browse… next to a path, Reset next to a select, the date range with Clear) misaligns. Text inputs also have only 4px horizontal padding, so typed text touches the border.

### 2.3 Three label components

- `Field` (`ui/Field.tsx`): renders a `<span>`, not a `<label>`, so clicking the label doesn't focus the control. 12.0px medium, secondary color. Used by Tracker, Engine settings and Settings tabs.
- `FormField` (`ui/FormField.tsx`): a real `<label for>`, but at 12.8px regular. Used by Filter, Save game, Engine.
- `LabeledTextField`'s own `label`: also `.form-field__label`. Inside a `Field` it adds a second, nested `.form-field` wrapper.

The same dialog type therefore shows labels at different sizes and weights, and screen-reader names often depend on duplicated `ariaLabel`s rather than real label association.

### 2.4 Dialog shells: three construction patterns

| Pattern | Dialogs | Title | Close ✕ | Footer |
|---|---|---|---|---|
| A. `DialogHeader` bar + `DialogFooter` | Tracker, Database trackers, Engine, Engine settings, File picker, Save game, Set position, Broadcast picker, Settings, Keybindings, Board settings | in a bordered header | yes | yes (Board settings: none) |
| B. title inside the body | `ConfirmDialog`, `ChoiceDialog` (and the ~15 dialogs built on them), New name, Properties, Promotion | `h2` in the body, no header rule | **no** | yes |
| C. fully custom | Filter games (**no title at all**; opens straight on tabs), Edit move and Edit initial comment (own padding, own action bar, **monospace** title), Variation selector | varies | no | custom |

Related drift:

- **Header layout:** `DialogHeader` puts title and subtitle in one `space-between` row, so the subtitle floats mid-header ("New tracker ··· Follow a player or a Lichess broadcast. ··· ✕"). It's centered in one dialog and right-aligned in another, depending on text length.
- **Widths:** min/max ranges (`320–500`, `480–640`) let content decide the width, plus one-off widths (500, 560, 640, 720) and a `min-height: 620px` on Filter. Dialogs resize as you switch tabs or as content loads.
- **Section headings, three styles:** bold sentence case (`Section` default: Tracker, Engine), small uppercase with tracking (`Section variant="divider"`: Filter), and eleven more hand-rolled uppercase labels using four letter-spacings (`0.02em`, `0.04em`, `0.05em`, `0.5px`).
- **Section rhythm:** a `Section` without a description puts its title 4px above the first label, so "Configuration / Name" reads as two list items. Between sections there are 40px (24px margin plus 16px body gap). That's too tight inside a group and too loose between groups.
- **Disclosure toggles:** Tracker's "Advanced" is a small ghost button with an SVG chevron. Engine's "▸ Advanced settings" is a full-width outlined 16px bold button with a text triangle.

### 2.5 Buttons: all outlined, weak hierarchy

Every variant is outline plus colored bold text (`ui.css` §Buttons). Primary and Cancel differ only in hue, so there's no visual "this is the action". At 16px semibold they're also the loudest element in every dialog. In professional desktop UIs the usual pattern is one **filled** primary per dialog, a quiet secondary, and text-only tertiary actions.

### 2.6 Copy and smaller details

- **Casing is mixed.** Labels are mostly sentence case ("Player username", "Max games per run"), but Title Case slips in: "White Rating", "Black Rating", "Rating Diff", "Game Length", "Theme Mode", "Light Theme", "Dark Theme", "Font Size", "Icon Size", "Piece Set", "Board Style", "Board Behavior". Settings › Appearance also repeats "Font Size" as both section title and field label.
- **Ellipsis is mixed:** "Loading…" / "Loading broadcasts…" vs "Loading games..." / "Filtering games..." / "Refreshing list...".
- **Monospace is inconsistent:** bare `monospace` in 7 rules, `Menlo/Consolas/Monaco` in 4, `ui-monospace, Cascadia Mono…` in 2. It's also used for dialog *titles* ("Edit move - 12. Nf3", `ChoiceDialog--mono-title`), where it looks like a debug string. Use it for FEN, paths and raw PGN only. Numbers in tables want `font-variant-numeric: tabular-nums`, not monospace.
- **Font stack:** `"Segoe UI", system-ui, …`. On Linux that becomes whatever `system-ui` is (Noto Sans here), on macOS SF and on Windows Segoe, so metrics and the look differ across platforms. See §3.1.
- **Hacks visible in markup:** `label="&nbsp;"` spacers to align buttons with inputs (`FilterDialog.tsx:267,324`), and an empty `FormField` used as a label for "Rating Diff".
- **Radii and motion:** `--border-radius` is used, but so are raw `2px`/`3px`/`10px`. Transition timings vary (`0.1s`, `0.12s`, `120ms`, `0.15s`, `70ms`). Add `--duration-fast` and `--duration-normal` tokens.
- **23 `outline: none` rules**, not all with a replacement focus style.

---

## 3. Target system

Short, role-based, and enforced in the primitives so individual dialogs don't need to decide.

### 3.1 Typography

Define **roles**, not sizes, with steps far enough apart to read as different levels. Values are at a 14px base; the tokens are ratios of the user-controlled base, so the setting scales them all. Implemented in `theme.css`:

| Role token | Size at 14px base / weight | Use |
|---|---|---|
| `--text-caption` | 12 / 400 | hints, metadata, badges, table secondary text, overlines (uppercase group labels, 600 + `--letter-spacing-overline`) |
| `--text-body` | 14 / 400 | body, **input values**, select values, checkbox labels, list rows, menu items, **button labels (600)**, **form labels (500, secondary color)** |
| `--text-heading` | 16 / 600 | section titles inside dialogs and panes |
| `--text-title` | 18 / 600 | dialog and page titles |
| `--text-display` | 24 / 600 | rare: empty states |

Line heights: `--leading-tight` (1.25) for headings and titles, `--leading-normal` (1.45) for body and captions.

Rules: inputs, buttons and form labels use `--text-body`, never smaller. Labels stand apart from values through weight and color, not a third near-identical size. (An earlier draft of this table had a 13px label step, which would have repeated the 1px-apart problem from §2.1.) Retire `2xs` (11.2px is below comfortable reading size on desktop). The old `--font-size-*` tokens stay, marked deprecated, until every rule has moved to a role.

**Font:** consider bundling **Inter** (variable, OFL) as the UI face, with `font-feature-settings: "cv11", "tnum"` on numeric columns. It gives identical metrics on all three OSes, which matters for a data-dense app, and it is the de facto "professional desktop app" face. The fallback stays `system-ui`. Add `--font-family-mono: ui-monospace, "JetBrains Mono", "Cascadia Mono", Menlo, Consolas, monospace` and replace all 13 mono declarations with it.

### 3.2 Controls

One height scale, shared by inputs, selects, number fields and buttons (`--control-height-*` and `--control-padding-x-*` in `theme.css`; heights are ratios of the base font size):

| Size | Height | Font | Padding-x | Use |
|---|---|---|---|---|
| `sm` | 26px | `--text-caption` | 8px | toolbars, dense table filters |
| `md` (default) | 32px | `--text-body` | 10px | all dialog forms |
| `lg` | 40px | 16px | 12px | the one hero input in a dialog |

- One focus treatment: `border-color: accent` + `box-shadow: 0 0 0 3px var(--color-accent-focus)` on `:focus-visible`, applied by a shared selector, not per component.
- Placeholders in `--color-text-muted`. Values left-aligned (including numbers, except inside compact steppers).
- `NumberInput` fills its column by default. `numeric` (80px) and `compact` (56px) are explicit opt-ins.

### 3.3 Buttons

| Variant | Look |
|---|---|
| `primary` | **filled** accent, `--color-text-on-accent`, 600 weight. One per dialog. |
| `danger` | filled error color, used only for the confirming action of a destructive dialog |
| `secondary` (today's default/cancel) | neutral: `--color-bg-surface` fill, 1px `--color-border`, primary text |
| `ghost` | no border or fill, secondary text, hover tint |

Button labels at `--text-body` / 600, same height scale as inputs (§3.2). That makes Browse…, Reset and Clear line up with their fields with no special classes, so `field__action-button` and `filter-dialog__clear-btn` go away.

### 3.4 One dialog shell

```
┌───────────────────────────────────────────┐
│ Title (text-title)                     ✕  │  header: 16px/20px padding
│ Subtitle (text-body, secondary)           │  subtitle *below* the title
├───────────────────────────────────────────┤
│ [optional TabsBar, full-bleed]            │
│ body: 20px padding, sections 24px apart,  │
│       fields 16px apart                   │
├───────────────────────────────────────────┤
│ [tertiary/ghost]        Cancel  [Primary] │  footer: 12px/20px
└───────────────────────────────────────────┘
```

- `Modal` gets `size: "sm" | "md" | "lg" | "xl"` → **fixed** widths `400 / 520 / 680 / 880` (clamped to the viewport), replacing min/max ranges and the one-off widths.
- `Modal` gets `initialFocus` (fixes B4) and renders the header and footer itself (`title`, `subtitle`, `footer` props), so a dialog can't skip them.
- `ConfirmDialog` and `ChoiceDialog` move onto the same shell (title in the header, ✕ present). Filter games gets a title ("Filter games"). Edit move and Edit initial comment use the standard footer and a normal-font title, with the move rendered as a mono "chip" ("Edit move · `12. Nf3`").
- Section headers: pick **one** style for dialog sections (recommendation: `--text-heading`, sentence case, no rule) and keep the uppercase micro-label only for pane and sidebar group labels (Favorites, Storage), defined once as `.overline`.

### 3.5 One form-field primitive

Merge `Field`, `FormField` and `LabeledTextField`'s label into one `FormField`:

```tsx
<FormField label="Player username" hint="…" error={err()} size="lg">
  {(id) => <TextInput id={id} … />}
</FormField>
```

It renders a real `<label for>`, stretches its control by default (fixes B3), shows `hint` or `error` underneath in `--text-caption`, and supports an inline `action` slot that matches heights automatically.

### 3.6 Copy rules

Sentence case for every label, title, tab and button ("White rating", "Game length", "Theme mode"). Use `…` (U+2026) for progress text and for buttons that open another dialog ("Browse…", "Add database…"). Never repeat a section title as the field label inside it.

---

## 4. Worked example: New tracker

Today (in order): Name (small, first, required) → Provider + Resource selects → Player username (small) → Refresh interval (a 47px number box) → Filters (checkbox column) → Advanced → Databases.

The player is the single most important input, yet it sits third, at 12.8px in a 195px box, below a name that is really derived from it.

Proposed:

1. **Header:** "New tracker" / subtitle below: "Import new games from a player or broadcast automatically."
2. **Source** as one segmented control: `Lichess player · Lichess broadcast · Chess.com player`. The Provider × Resource pair has exactly three valid combinations, so a single control removes the invalid one and the reset logic in `changeProvider`/`changeResource`.
3. **Hero field** (`size="lg"`, full width, autofocused): "Player username" with a provider prefix adornment (`lichess.org/@/`), or "Broadcast" with the Browse… button at matching height.
4. **Name** becomes optional and secondary, pre-filled from the username ("DrNykterstein · Lichess") until the user edits it. Validation no longer blocks on it.
5. **Refresh:** a select with presets (Hourly, Every 6 hours, Daily, Weekly, Custom…) instead of a raw hours number.
6. **Filters:** Rated and Color as small segmented controls. Time controls and Variants as a wrapping row of toggle chips (they read as a set, and they no longer fall into a single column).
7. **Databases:** keep the list, and give the empty state an inline "Add database…" button instead of a separate toolbar row.
8. **Footer:** `Cancel` (secondary) + `Create tracker` (filled primary).

---

## 5. Rollout plan

Ordered so each step is small, reviewable and visible:

1. **Bugs B1–B6.** Mostly one-liners. B1 needs a migration of stored `fontSize` values (or a new `ui_scale` key) so existing users don't see a jump.
2. **Tokens.** Add the role tokens (§3.1), control sizes (§3.2), `--font-family-mono` and duration tokens, and move every monospace stack and transition timing onto them. The old `--font-size-*` names stay as deprecated tokens with their current values, so this step changes nothing visually by itself; steps 3–4 move each rule to a role on purpose, instead of a blanket alias shifting ~180 rules at once.
3. **Primitives.** Rework `.btn`, `.text-input`, `SelectField`, `NumberInput` and `CheckboxRow` to the shared heights, fonts and focus style. Merge `Field`/`FormField` into one `FormField`. Add `size`/`initialFocus`/`title`/`footer` to `Modal`. Most dialogs improve at this step without being edited.
4. **Dialog migration.** Move the pattern B and C dialogs onto the shell (Confirm/Choice first: one change fixes about 15 dialogs). Then Filter, Edit move, Edit initial comment, Properties, Promotion and Variation selector. Delete the local overrides this makes redundant (`SaveGameDialog.css:35`, `field__action-button`, `filter-dialog__clear-btn`, `&nbsp;` labels).
5. **Tracker dialog redesign** (§4), as the showcase.
6. **Copy pass:** casing and ellipses (mechanical; a grep list is in §2.6).
7. **Guardrails.** Add a Biome/stylelint-style check, or a tiny script in `pnpm check`, that rejects raw `font-size:`/`font-family:` values and `letter-spacing` outside `theme.css`/`ui.css`. Add a short "Design rules" section to `AGENTS.md`: which tokens to use for which role, and always use `Modal`'s shell and `FormField`. Several models working on the project is what caused the drift; a written rule plus a lint is what stops it coming back.

Main app surfaces (file explorer, games table, move list, panes) were only surveyed via CSS here, not rendered. They mostly use `base`/`sm`/`xs` reasonably. Steps 2–3 will shift them slightly, so they deserve a visual pass after step 3.

---

## Progress

Branch `fix/ui-review-bugs`:

- **Step 1 (bugs B1–B6): done.** Also fixed: select values were centered once triggers stretched.
- **Step 2 (tokens): done.** Deviation from §3.1 as first drafted: no separate 13px label size (see §3.1).
- **Found while doing step 3:** `index.tsx` imported `App` (and with it every component stylesheet) before the global `ui.css`. So at equal specificity the shared primitives silently beat components' own rules, for example capping Add engine at 500px and dropping the explorer's row gap. The globals now load first, and a computed-style diff showed only restorations.
- **Step 3 (primitives): done.** One control height, type and focus ring for inputs, selects, number fields and buttons; filled primary buttons; one label style; fixed dialog widths (`Modal size`); a stacked dialog header. Default dark theme text-on-accent changed to dark (7.6:1) for the filled buttons. Not done yet: merging `Field`/`FormField`/`LabeledTextField` into one component and giving `Modal` built-in header and footer props. Both are structural refactors, deferred to step 4 alongside the dialog migration.
- **Step 4 (dialog migration): done.**
  - `Modal` now takes `title`, `subtitle`, `icon`, `headerContent` and `footer`, and renders the standard header (Kobalte `Title`, so the dialog is named by its title) and footer. Every dialog in the app uses it. No dialog builds its own header or action bar any more, and `ariaLabel` is only needed for a dialog without a title.
  - `Modal` focuses `[data-autofocus]` on open, or else the dialog itself, never the ✕. Confirm dialogs autofocus Cancel, so pressing Enter right after a dialog opens never confirms.
  - `Field` merged into `FormField` (label, hint, error, trailing `action`). `FormField` links its label to the control: `for`/`id` for `TextInput` and `aria-labelledby` for selects and number fields. `LabeledTextField` is a thin wrapper over `FormField` + `TextInput`.
  - New `Disclosure` (chevron toggle, optional count badge) replaces the two hand-made "Advanced" toggles in Add engine and New tracker.
  - `Section` has an `action` slot. Settings › Engines uses it in place of a custom header.
  - Every dialog width now comes from the size scale (sm 400 / md 520 / lg 680 / xl 880). Settings and Board settings keep their 720px, fixed-height layout via `--dialog-width`.
  - Filter games: title and subtitle, no `&nbsp;` spacer labels; "Rating difference" is a normal field; date clearing is an icon button.
  - Edit move, Edit initial comment and Insert move: normal-font titles, with the move shown as a monospace `.code-chip`.
  - Removed dead CSS (old toggles, path row, per-dialog title/action rules, `.dialog--wide`).
- **Step 5 (tracker dialog redesign): done**, following §4.
  - Source is one segmented control with only the three valid choices, which replaces `changeProvider`/`changeResource`. The player username (with a `lichess.org/@/` or `chess.com/member/` prefix) or the broadcast id is the large, autofocused main field.
  - The name is optional and defaults to "user · Provider", or to the name of a broadcast chosen in the picker. That picker now returns the name too.
  - Refresh uses presets plus Custom… (hours).
  - Rated and Color are small segmented controls; time controls and variants are toggle chips.
  - With no database, the dialog shows an empty state with an inline "Add database…" button (verified: with no database, nothing is imported); otherwise that button sits in the section header.
  - The primary button reads "Create tracker".
  - New shared primitives:
    - `SegmentedControl` (Kobalte, radio semantics)
    - `ToggleChips` (`aria-pressed` buttons)
    - `TextInput leading=` (fixed prefix inside the field)
    - `Button size="lg"`
- **Step 6 (copy pass): done.**
  - **Sentence case** for the remaining Title Case labels, titles, tabs and buttons ("Board & pieces", "Game viewer", "Piece set", "Set position", "Clear board", "View games", …). Proper names stay capitalized: variant names, UCI option names, Elo, Chess Browser.
  - **Appearance** no longer repeats "Font Size" as section and field: the section is "Text" and the field "Font size".
  - **Ellipses:**
    - Every progress string and placeholder uses `…`. Chess move numbers (`12...Nf3`) keep three dots, as notation.
    - So do the menu items that open a dialog asking for more input: New database…, New PGN database…, New folder…, Rename…, Edit comment…. Confirmations and Properties don't, following the usual menu convention.
- **Step 7 (guardrails): done.**
  - `pnpm check` now also runs `scripts/check-design-tokens.mjs`, a dependency-free Node script. In every stylesheet except `theme.css`, it fails on:
    - a raw `font-size` (it must use a role token)
    - a raw `font-family` or `letter-spacing`
    - raw `transition` durations
  - Exceptions need an own-line `/* design-tokens-ignore: reason */`. Four exist: board coordinates, the timer ring's text and its per-frame transition, and the code chip's relative size.
  - The deprecated `--font-size-2xs/xs/sm/lg` tokens are capped at their current 110 uses. The script reports when the cap can be lowered.
  - Raw letter-spacing values were replaced by `--letter-spacing-overline` and a new `--letter-spacing-caption` (0.02em, for pills).
  - AGENTS.md has a "Design rules" section covering tokens, controls, forms, dialogs, copy and exceptions.
- **Round 2 (main surfaces): done.**
  - Disabled toolbar icons are faded glyphs, without the outline box `.btn:disabled` gave them.
  - One switcher style: the main Databases/Tasks switcher uses `TabsBar` (now with icons and a count badge), the Tasks filter uses `SegmentedControl`, and `SectionSwitcher` is gone.
  - Task cards carry their status in the pill only (failures keep a slim edge). Remove is a small close button in the header, and Abort and Clear finished are small buttons.
  - The explorer's busy dot sits before the size/date columns instead of pushing them out of line.
  - Games table:
    - Number columns are right-aligned with tabular digits.
    - Results are neutral: decisive results use the body color and draws the secondary one, not blue/red.
    - The toolbar is grouped, with dividers drawn only between groups that render buttons.
  - Move list:
    - Comments are proportional text.
    - NAGs attach to their move.
    - Variations use the caption size at every depth.
  - The engine footer with no engine says "No engine" and offers "Add engine…".
  - The empty Databases pane has a title, a pointer to the explorer and "New database…" / "New game" actions.
  - All 110 legacy `--font-size-*` uses moved to role tokens. The old tokens are deleted, and the check rejects any direct `--font-size-*` use.
- **Round 3 (spacing and radius): done.**
  - There are new tokens `--spacing-2xs` (2px), `--border-radius-sm` (2px) and `--border-radius-full` (pills).
  - All 94 raw spacing and radius values were moved onto the scale. Off-scale values snapped to the nearest step.
  - The game viewer's side panels now use the same inline padding as the move list (12px rather than 14px), so their left edges line up.
  - Four dead rules from the pre-`Modal` comment and annotation dialogs were removed.
  - The token check now covers padding, margin, gap and border-radius. Two geometric offsets carry `design-tokens-ignore` comments: the list row's active bar and the slider thumb.
- **Round 4 (trackers): done.**
  - Bugs:
    - Badges had no base style (only Properties styled its own); `.badge` now carries the pill in `ui.css`.
    - Danger icon buttons drew a red box; coloured icon buttons are now plain glyphs that tint on hover.
    - Retrying after a database failed to attach no longer creates a second tracker.
    - The broadcast picker ignores stale responses, follows the server's page numbers and disables Select with nothing selected.
    - Delete errors say what failed, and switching source can't apply another source's capabilities.
  - Tracker dialog:
    - Databases come right after what to follow, each with name, folder, games imported, last run and error.
    - Edit mode states the fixed source in the subtitle.
    - A missing username is reported on the field. `FormField` now marks its control invalid, with a red outline and `aria-invalid`.
    - Lichess extras have real labels: a "Computer analysis" choice, plus switches for clock times and engine evaluations.
  - `TrackerCard`:
    - Name with one status badge, then a "Lichess player · @name" line and a dot-separated detail line.
    - Filters in words, and the error text itself.
    - Wording shared by every tracker surface lives in `lib/trackerFormat.ts`.
  - A database's Trackers dialog:
    - Each row has its own Run button, and one "Run all due (n)" runs every due tracker.
    - "New tracker…" opens the tracker dialog with this database already added.
  - The broadcast picker:
    - Built from `SegmentedControl`, `TextInput`, `Button`, `Badge` and `Meter`.
    - Cards show location, time control and players instead of the URL slug.
    - The current results stay visible, dimmed, while a search or page loads.
