# Board Styles

Board and piece styles are configured in the user's `config.toml` file. The
selected names are set at the top level:

```toml
piece_set = "companion"
board_style = "maple"
```

The available built-in styles are reported by the `get_style_catalog` command.
The bundled piece sets are `alpha`, `cburnett`, `chessbase`, `classic`,
`companion`, `diagram`, `dyche`, `fresca`, `leipzig`, `merida`, and `neo`;
the `companion` piece set and `maple` board style are the application
defaults.

## Configuration Shape

Named piece sets are tables below `piece_sets`, and named board styles are
tables below `boards`:

```toml
piece_set = "my_pieces"
board_style = "my_board"

[piece_sets.my_pieces]
wp = "..."
wn = "..."
# ...the remaining ten pieces...

[boards.my_board]
background = "..."
```

Names are user-defined. The value of `piece_set` must match a table under
`piece_sets`, and the value of `board_style` must match a table under `boards`.

## Built-In Styles

Built-in styles refer to assets bundled with the application. They do not need
to duplicate their image or CSS data in `config.toml`:

```toml
piece_set = "companion"
board_style = "maple"

[boards.maple]
builtin = "maple"
```

Piece sets are resolved from their 12 image assets (the bundled sets ship
under the application's `public/piece/<name>/` directories), so no special
`builtin` table is needed for them. The `builtin` name for a board must refer
to a style included in the application's style catalog.

## Custom Piece Sets

Custom piece sets require all 12 piece keys. The keys are:

```text
wp white pawn       bp black pawn
wn white knight     bn black knight
wb white bishop     bb black bishop
wr white rook       br black rook
wq white queen      bq black queen
wk white king       bk black king
```

Each value may be:

- An inline `data:` URL, optionally wrapped in `url(...)`
- An `http://` or `https://` URL
- An absolute local filesystem path
- A path relative to the directory containing `config.toml`

For example, a set using local files:

```toml
piece_set = "local_pieces"

[piece_sets.local_pieces]
wp = "pieces/white-pawn.svg"
wn = "pieces/white-knight.svg"
wb = "pieces/white-bishop.svg"
wr = "pieces/white-rook.svg"
wq = "pieces/white-queen.svg"
wk = "pieces/white-king.svg"
bp = "pieces/black-pawn.svg"
bn = "pieces/black-knight.svg"
bb = "pieces/black-bishop.svg"
br = "pieces/black-rook.svg"
bq = "pieces/black-queen.svg"
bk = "pieces/black-king.svg"
```

The same set can use remote assets or inline data URLs:

```toml
[piece_sets.mixed_pieces]
wp = "https://example.com/pieces/wp.svg"
wn = "url('data:image/png;base64,...')"
wb = "/home/user/pieces/wb.svg"
wr = "pieces/wr.svg"
wq = "pieces/wq.svg"
wk = "pieces/wk.svg"
bp = "https://example.com/pieces/bp.svg"
bn = "pieces/bn.svg"
bb = "pieces/bb.svg"
br = "pieces/br.svg"
bq = "pieces/bq.svg"
bk = "pieces/bk.svg"
```

The entire set is validated before it is applied. If one asset is missing or
cannot be loaded, no pieces from that set are applied and the bundled default
piece set is used instead.

## Custom Board Styles

There are several levels of board customization.

### Solid Colors

A simple board only needs `light` and `dark` colors:

```toml
board_style = "blue"

[boards.blue]
light = "#dceaf7"
dark = "#5b82a8"
```

### Theme-Adaptive Board

The bundled `theme` board resolves its squares from the active UI theme
instead of fixed hex values, so it tracks light/dark theme switches with no
further configuration:

```toml
board_style = "theme"

[boards.theme]
light = "var(--color-bg-surface)"
dark = "var(--color-selection-bg)"
```

Any custom board may use the same pattern: `light`/`dark` accept
`var(--theme-token)` references, where the token is a kebab-case theme key
(see `src/themes.ts` for the snake_case to kebab-case mapping). The reference
resolves live, so editing the theme repaints the board immediately.

### Complete Board Texture

A complete board texture is useful for wood grain, paper, patterned, or
Horsey-style boards. The asset represents the entire 8x8 board, so individual
light and dark squares can have different variations:

```toml
board_style = "horsey"

[boards.horsey]
background = "boards/horsey.svg"
background_size = "cover"
```

Textures may also be inline or remote:

```toml
[boards.inline_texture]
background = "url('data:image/svg+xml;base64,...')"
background_size = "cover"
```

### Per-Square Assets

For separately supplied square textures, use the `squares` subtable. Square
names must be valid chess squares from `a1` through `h8`:

```toml
[boards.square_texture]
light = "#eee"
dark = "#777"

[boards.square_texture.squares]
a1 = "textures/a1.png"
a2 = "textures/a2.png"
h7 = "textures/h7.png"
h8 = "textures/h8.png"
```

Per-square assets override the normal board background for the squares they
define. This allows a style to provide only a few special squares while using
colors or a complete texture for the rest.

The board source precedence is:

1. Per-square assets
2. Complete `background` texture
3. `light` and `dark` colors

A board must provide a complete background texture or both valid `light` and
`dark` values. Invalid colors, missing files, failed remote assets, and invalid
square names reject the complete board style rather than producing a partially
broken board.

## Arrow and Circle Colors

The arrows and circles drawn on the board (user annotations plus the
previous-move and engine suggestion arrows) are themed by solid-chessboard
brushes. Every brush color is a CSS custom property reference, so themes and
custom CSS can override any of them by setting the variable on any ancestor of
the board (for example `:root`):

| CSS variable | Default | Used for |
| --- | --- | --- |
| `--scg-brush-green` | `#15781B` | Green annotation arrows/circles (`%cal`/`%csl` `G`) |
| `--scg-brush-red` | `#882020` | Red annotation arrows/circles (`R`) |
| `--scg-brush-blue` | `#003088` | Blue annotation arrows/circles (`B`) |
| `--scg-brush-yellow` | `#e68f00` | Yellow annotation arrows/circles (`Y`) |
| `--scg-brush-last-move` | `#8B5CF6` | Previous-move arrow (when the previous-move highlight is set to "Draw arrow") |
| `--scg-brush-engine` | `#0092CC` | Engine suggestion arrows (dashed, up to three, fading by rank) |

```css
:root {
	--scg-brush-engine: #c768ff;
}
```

These are board-overlay colors, not part of a board style entry: they apply
globally regardless of the selected board style.

## Fallbacks and Errors

Styles are loaded atomically. When a selected style cannot be loaded, the
application keeps the user's TOML unchanged, uses the bundled `companion`
piece set or `maple` board, and displays a diagnostic describing the failed
style and asset. The application never applies only part of a piece set.

For local paths, absolute paths are used as written. Relative paths are
resolved relative to the actual directory containing `config.toml`, not the
application's working directory.
