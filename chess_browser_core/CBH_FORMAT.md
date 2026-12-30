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
| Annotations (`.cba`) | Per-move comments (text before/after, Windows-1252, language-tagged), symbol NAGs (side-dependent bytes mapped to standard PGN NAGs), highlighted squares and arrows (as `%csl`/`%cal` comment tags). Entries are keyed by global ply (variations consume ply numbers); entries off the mainline are dropped. Annotator name (`.cbc` index) exports as an `Annotator` tag. |
| Player/tournament indexes | `cbp`/`cbt` names, places, dates; used for listings, filters, and pagination over record ids. |

Variations are decoded (they advance the move cipher, per the format) but are
not emitted — mainline-only output, like the listing pipeline. Annotations
that point at variation plies are therefore dropped, not misplaced.

## Tournament type (`.cbt`)

Offsets into the 99-byte tournament record:

| Byte | Meaning |
|---|---|
| 83 | Low five bits: 2 match, 3 round robin, 4 Swiss, 5 team, 6 knockout, 7 simul, 8 Scheveningen. Bit `0x20`: blitz; bit `0x40`: rapid. |
| 84 | Bit 0: team event. |
| 89 | Number of rounds. |

Types 2 to 5 and both time controls were seen in real files; 6 to 8 were not,
and are taken from other descriptions of the format. The crosstable uses the
type only as a hint, where the pairings leave the format open.

## Teams (`.cbe`, `.cbj`)

The crosstable reads who played for which team. `.cbe` lists the teams, in
the same layout family as `.cbp`: a 28-byte header (count at 0, record size
minus 9 at 12, both little-endian, grown by the byte at 24), then 72-byte
records:

| Bytes | Meaning |
|---|---|
| 0..9 | Search tree node. |
| 9..54 | Name, Windows-1252, zero-terminated. |
| 54..58 | Team number, little-endian; 2 and up for a club's further teams. |
| 58 | 1 for a team of one season. |
| 59..63 | Year, little-endian. |
| 63 | Country. |
| 64..68 | Number of games, little-endian. |
| 68..72 | First game (1-based), little-endian. |

`.cbj` has a 32-byte header (record size at 4, count at 8, little-endian) and
one record per `.cbh` record. Bytes 0..4 and 4..8 are the ids of White's and
Black's team, big-endian, -1 for none; the rest is not read. The records are
78 bytes long in Mega Database 2010; the size comes from the header.

Checked on Mega Database 2010: 416,262 games name a team, and the game counts
and first games stored in all 12,503 team records agree with them.

Byte 30 of a `.cbh` record is the subround: the board in team events, the
game in longer matches.

## Files used

`cbh` (headers), `cbg` (moves), `cbp` (players), `cbt` (tournaments),
`cba` (annotations), `cbc` (annotator names), `cbe` and `cbj` (teams, for the
crosstable). All are optional except
`cbh`/`cbg`; a missing `.cba` simply means no game carries annotations.
Not read: `cbs` (source index), multimedia, opening keys, search boosters.

## The `.cba` annotation file

Each game record carries a `cba_offset` (CBH record bytes 5..9) into the
`.cba` file. Blobs are contiguous (`start + length` = next blob) and laid
out as:

* 10-byte per-game prefix (skipped — appears to echo a record index),
* big-endian u32 total length measured from the blob start,
* repeated `[3-byte big-endian ply][entry]` pairs. The ply is the 0-based
  position in the game counting every decoded ply (variations and null
  moves consume numbers — same counter as the CBG cipher's move count).
  `0xFF FF FF` marks game-level (non-move) entries.
* each entry: `[1-byte type][2-byte big-endian length = content + 6][content]`.

Entry types: `0x02` text after move, `0x82` text before move (both
2-byte big-endian language id + Windows-1252 prose; the lang-0 variant wins
when several languages share a ply), `0x03` symbol (up to three bytes →
standard PGN NAGs, some side-dependent: e.g. `0x16` → `$22`/`$23`,
`0x84` → `$132`/`$133`), `0x04` highlighted squares (color + 1-based
column-major square pairs), `0x05` arrows (color + from + to triples), and
≈12 further types (sound, picture, training, medal, …) skipped by length.

Verified byte-for-byte against libcbh's MIT-licensed `Annotation/TestBase`
fixture (committed under `tests/fixtures/cbh_annotation/`); the side-NAG
mapping follows libcbh's decoder, which intentionally deviates from
ChessBase's own PGN export (ChessBase emits raw byte values such as `$138`).

## Why some games are still skipped

Whole-database transfers never abort on a single bad game; failures are
counted (`games_skipped` carries the exact number) and the first 100 reasons
per extraction are reported. Measured on a full scan of Mega Database 2010
(4,463,293 games, before Chess960 support landed): **302 failures (0.0067%)**,
of which 8 were the Chess960 games that now decode — leaving ≈294 skipped
(0.0066%).

| Skip reason | Mechanism | Share |
| --- | --- | --- |
| Undiagnosed CBG decode failures | These are real, valid games; the limitation is ours. An earlier hypothesis blamed inline annotation blocks in the CBG stream, but libcbh's annotated fixture (and every fixture blob inspected since) shows annotated games' blobs contain only moves and push/pop markers — comments/NAGs live exclusively in the `.cba` sidecar, which is now decoded. The ≈282 failures are caused by something else in those specific blobs and need re-diagnosis against the failing records. | ≈282 |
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
| `testbase_symbol_and_prefix_nags`, `testbase_evaluation_nags_are_side_dependent`, `testbase_text_comments` | The committed libcbh `Annotation/TestBase` fixture: symbol/evaluation/prefix NAG mappings (incl. side-dependent variants), text before/after placement, against the C++ decoder's expectations. |
| `testbase_annotations_round_trip_through_pgn` | Direct ingest and PGN-text round-trip produce identical annotations and identity hashes for all four fixture games, plus the `Annotator` tag. |
| `testbase_game_view_carries_annotations` | Game views built from CBH records carry `.cba` comments. |
| `cba_entries_off_the_mainline_are_dropped`, `cba_text_before_attaches_to_previous_move_and_tags_decode` | Ply-keyed overlay: variation/game-level entries dropped, text-before → previous move, `%csl`/`%cal` tag encoding. |
| `games_name_their_teams`, `damaged_files_only_cost_the_teams` | Team names, numbers and ids; damaged team files never keep a database from opening. |
| `team_matches_have_crosstables` | Teams and boards reach the crosstable. |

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

* Undiagnosed ≈282 skipped Mega games — re-diagnose now that the
  inline-annotation hypothesis is withdrawn (see skip table above).
* `.cbs` source index (`SourceTitle`/`Source`/`SourceDate` tags); source id
  sits in CBH record bytes 21..23.
* Multi-language annotation variants are collapsed (lang-0 wins); per-language
  retention would need API surface.
* Annotations inside variations are dropped (mainline-only variation model).
* 2CBH (ChessBase 17+) read support.
* Castling rights are exported KQkq-style even when a 960 database stored
  file-specific (X-FEN) letters; equivalent for our purposes since
  `CastlingMode::detect` reconstructs the real rook squares from the FEN.
* Newer (≈CB15/16-era) CBH records move the per-game date field 4 bytes
  later (record bytes 28..30 instead of 24..26, Mega-2010-verified position);
  dates in such databases currently fall back to the tournament date.
