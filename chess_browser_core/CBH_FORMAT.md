# ChessBase CBH Support

Read-only support for classic ChessBase databases (CBH era, ChessBase 6–16).
Implementation lives in `chess_browser_core/src/chessbase/`; the format
reverse-engineering is based on Yarin's public spec (talkchess 29468)
cross-checked against the table extraction in libcbh, and verified against
real databases (Mega Database 2010, 4,463,293 games).

## What is supported

| Aspect | State |
| --- | --- |
| Database detection | `*.cbh + *.cbg` (stem, file, or directory paths). 2CBH (ChessBase 17+) is detected and rejected with `IncompatibleVersion`. |
| Game headers | Players, event/site, date (per-game with tournament fallback), round, result, Elo. All fields big-endian; verified against exact FIDE-list values. |
| Move decoding — standard games | Full mainline decode from the CBG cipher (`sem = LOOKUP[raw − count]`), including variation push/pop bookkeeping and multibyte (from/to/promotion) moves. |
| Move decoding — Chess960 games | Full support (flags `0x0a`): dedicated lookup table with the count subtracted *after* the lookup (`LOOKUP960[raw] − count`), 36-byte setup blob (4-bit piece codes + 8 trailing bytes), king-captures-rook castling UCI. Verified ply-for-ply against the published PGNs of all eight Aronian–Svidler games, Wch Chess960 Mainz 2006 (Mega records 3651220–3651227). |
| Setup positions | 28-byte standard setup blob (5-bit codes) and 36-byte Chess960 blob; exported as FEN + `SetUp` tags. |
| PGN export | Tags + replayed movetext via `ChessbaseDb::game_pgn_text`. Chess960 games additionally carry `Variant "Chess960"`; the FEN is always KQkq-style (shakmaty parses it with `CastlingMode::detect`, so displaced-rook castling works everywhere in the app). |
| Player/tournament indexes | `cbp`/`cbt` names, places, dates; used for listings, filters, and pagination over record ids. |

Variations are decoded (they advance the move cipher, per the format) but are
not emitted — mainline-only output, like the listing pipeline.

## Files used

`cbh` (headers), `cbg` (moves), `cbp` (players), `cbt` (tournaments).
Not read: `cba` (annotations), `cbc`/`cbs` (annotators/sources), multimedia,
opening keys, search boosters.

## Why some games are still skipped

Whole-database transfers never abort on a single bad game; failures are
counted (`games_skipped` carries the exact number) and the first 100 reasons
per extraction are reported. Measured on a full scan of Mega Database 2010
(4,463,293 games, before Chess960 support landed): **302 failures (0.0067%)**,
of which 8 were the Chess960 games that now decode — leaving ≈294 skipped
(0.0066%).

| Skip reason | Mechanism | Share |
| --- | --- | --- |
| Inline annotation/symbol blocks | The CBG grammar for annotated games is not implemented. Annotation markers decode to the push semantic, the decoder swallows the remainder of the mainline, and the resulting stream eventually produces an illegal move (caught by shakmaty during replay) or an unresolvable slot. These are real, valid games — the limitation is ours. | ≈282 |
| Setup position rejected | The decoded setup FEN fails shakmaty validation (`PositionError`), e.g. impossible placements in a handful of records. No FEN repair heuristic is attempted. | ≈7 |
| Marked undecodable | CBG start-byte flag bit 0x05 — ChessBase itself marks these records as not decodable by the regular scheme. | ≈5 |

All three classes surface as `DatabaseCorrupt`-style errors per game and are
skipped by the transfer pipeline; nothing poisons the destination database.

### Deliberate non-skips (by design)

* **Guiding texts and deleted records** are not games; they are filtered out
  of listings and never get ids. Game ids are CBH *record indices*, not dense
  ordinals — whole-database transfers resolve `all_game_ids()` for exactly
  this reason.
* **Filter selectors are ignored** for whole-database chessbase transfers
  (drag the DB / Convert = whole transfer + file registration). Filtered
  copies go through row selection or the clipboard path.

## Verification suite

| Test | What it pins |
| --- | --- |
| `sparse_db_uses_record_indices_not_ordinals` | Guiding/deleted records must not shift game ids (regression for the whole-DB transfer bug). |
| `synthetic_chess960_blob_decodes`, `synthetic_chess960_db_exports_pgn_with_variant_tag` | 960 setup bitstream, 960 cipher, and `Variant`-tagged PGN export without any mounted database. |
| `synthetic_variation_counts_globally` | Standard-cipher push/pop count semantics. |

### Real-database tests (currently removed, available off-tree)

The tests below originally ran against a locally mounted "Mega Database 2010"
image and expected hard-coded real-world values. They were removed because no
test may require a multi-GB commercial database on the developer machine.
Recreate them (with exact record ids/searches adapted to games in the sample)
when a small sample CBH database — a few hundred real games committed
in-tree, generated from a ChessBase export — is available.

* **Big-endian tag decoding (Elo/date):** `fischer_spassky_1972_game6_castles`
  (locates the game by opponent search + UCI move prefix
  `c2c4 e7e6 g1f3 d7d5 d2d4 g8f6 b1c3 f8e7 c1g5 e8g8` — black castles
  kingside, a path the synthetic fixtures never exercise — then asserts
  `white_elo 2785`, `black_elo 2660`, date `1972-07-23`,
  `WhiteWins`, round `"6"`). Companion: `carlsen_kramnik_tal_2009_elo_and_date`
  (Carlsen as white vs Kramnik, Nimzo-Indian draw prefix
  `d2d4 g8f6 c2c4 e7e6 b1c3 f8b4 d1c2 e8g8 a2a3 b4c3 c2c3 d7d5 c4d5 f6e4 c3c2 e6d5`,
  white/black Elo `2801/2772`, date `2009-11-05`, `Draw`, white
  `"Carlsen, Magnus"`, black `"Kramnik, Vladimir"`).
  Regression guard: record Elo/date fields are big-endian, NOT little-endian
  with a historic +1800 date offset misread.
* **Header invariants** (`mega_header_invariants` in `cbh.rs`): total cbh size
  equals `records * 46` with no trailing bytes, `read_cbh` entry count, and
  `games_plus_one` header field within ±2 of the game-record count.
* **Sample-wide decode health** (`sample_decodes_cleanly`): over a ≥500-game
  sample, decode error rate (excluding deliberately undecodable games flagged
  0x05) < 0.5%; stored byte-45 mainline length agrees with decoded move count
  (2n or 2n-1 plies) in >95% of games with that field; >99% of per-game dates
  calendar-plausible (1400–2010, month ≤ 12, day ≤ 31); >99.9% of Elo slots
  unset or plausible (400–3000).
* **Chess960 PGN replay** (`mega_chess960_mainz_2006_replays_exactly`): the
  eight real Chess960 games (Wch Chess960 Mainz 2006) decode with correct 960
  start FENs and replay ply-for-ply against the published pgn4web SAN text
  (the reference table of FEN/SAN pairs is recorded in git history, commit
  `55637dd`).

## Known gaps (future work)

* Annotation/symbol block grammar (`cbg`) — would recover the ≈282 skipped
  games and mainline annotations.
* Annotations file (`cba`) is never opened; comments/NAGs in CBH databases
  are not imported.
* 2CBH (ChessBase 17+) read support.
* Castling rights are exported KQkq-style even when a 960 database stored
  file-specific (X-FEN) letters; equivalent for our purposes since
  `CastlingMode::detect` reconstructs the real rook squares from the FEN.
