# Board Styles

The bundled board and piece styles are reported by the `get_style_catalog`
command. The current Chessground package provides `brown` and `cburnett`.
The defaults are selected in `config.toml` with `boardStyle = "brown"` and
`pieceSet = "cburnett"`.

Custom piece sets use `wp`, `wn`, `wb`, `wr`, `wq`, `wk`, and the corresponding
`b*` keys. Values may be inline `data:` URLs, remote URLs, absolute paths, or
paths relative to the directory containing `config.toml`.

Custom boards may provide a complete `background` texture, `light` and `dark`
colors, or per-square assets under `[boards.name.squares]`.
