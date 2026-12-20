# Chess Browser Database Format

Chess Browser Database (CBDB) is the native database format used by Chess
Browser. A database is a directory whose recommended root-folder suffix is
`.cbdb`. The suffix is a naming convention, not part of format detection:
older databases with extensionless directory names remain valid and are
opened by inspecting their contents.

The current format era is **v5** (`chess_browser_core/src/format.rs`, `CURRENT_VERSION`).
This document describes v5 as implemented; the [Format Changelog](#format-changelog)
at the end tracks what changed between versions.

## Root Layout

```text
name.cbdb/
├── games.dat                     game records, appended (component 0)
├── games.idx                     authoritative per-game offset/hash entries
│                                            (component 1)
├── games.ckp                     (optional) block-chained checksums sealing
│                                            the games pair, updated on write
├── metadata.db                   SQLite: tags, deletions, annotations,
│                                            import-source attribution
├── games.facts                   (optional) per-game facts mirrored from
│                                            metadata.db (component 4)
├── games.facts.lock              advisory lock serializing facts rebuilds
├── db.lock                       cross-process reader/writer lock
├── indexes.lock                  advisory lock serializing rebuilds/migration
├── ops.journal                   (transient) intent journal, removed on commit
├── metadata.db.tmp               (transient) migration's rebuilt metadata,
│                                            renamed over metadata.db
├── ingested_files                (optional) imported-PGN hash/path registry
├── indexes.dirty                 (legacy full-rebuild marker, still honored)
├── positions.dirty               (optional per-index full-rebuild marker)
├── mask.dirty                    (optional per-index full-rebuild marker)
├── index_dirty_ids               (optional) queue of edited game ids awaiting
│                                            incremental re-indexing
├── index_tombstones              (optional) generation map hiding stale postings
├── positions/
│   ├── manifest                  authoritative active-segment list
│   └── seg_NNNNN.{dat,idx}       segments
└── mask/
    ├── manifest
    └── seg_NNNNN.{dat,idx,flt}   segments + optional key filters
```

Everything except `games.dat`, `games.idx`, `metadata.db`, the two index
directories and the `ingested_files` registry is operational state that can be
recreated by normal database maintenance: locks are OS-managed, the journal is
resolved at open time, markers/lists self-heal, orphaned segment files are
swept on open, and `games.facts` is rebuilt from `metadata.db` whenever it is
missing or stale. The registry is the exception because it records import
history (source hash → path, size, mtime) that no maintenance pass re-derives;
losing it only costs the "already ingested" fast path and per-source file
stats.

## Versioning

### The v4 file header

Every binary file starts with a 32-byte little-endian, self-describing header:

| Bytes | Meaning |
| --- | --- |
| 0..4  | ASCII magic `CBDB` |
| 4..6  | `layout_epoch` — cross-component layout contract, currently `1` |
| 6..8  | `component_id` — which part of the database this file belongs to |
| 8..10 | `component_version` — payload version of that component |
| 10..12| `header_size` — echoed header length, currently `32`; lets headers grow without epoch bumps |
| 12..16| `flags` — bit 0 = `SEALED`: `payload_checksum` is valid |
| 16..24| `payload_checksum` — xxh3-64 over all bytes after the header (sealed files only; zero otherwise) |
| 24..32| reserved, zero |

Component ids:

| Id | Component | Files | Current version |
| --- | --- | --- | --- |
| 0 | game data | `games.dat` | 2 |
| 1 | game index | `games.idx` | 2 |
| 2 | exact-position index | `positions/seg_*.{dat,idx}` | 3 |
| 3 | mask index | `mask/seg_*.{dat,idx}` | 2 |
| 4 | game facts | `games.facts` | 1 |

Two independent version axes exist:

* **`layout_epoch`** changes only when components cannot evolve independently
  (header layout, manifest semantics, …).
* **`component_version`** changes when exactly one component's payload layout
  changes. Readers accept any component version they understand, so a
  component-only change never forces a rewrite or rebuild of anything else.
  `CURRENT_VERSION` (= 5) is the user-facing *era* reported by `status` and
  named in migration output; it advances whenever any supported version moves.

A directory is readable when every file's component version is understood —
there is no global gate anymore.

### Checksum policy

Checksum placement follows mutability:

* **Immutable-on-write segment files** carry the `SEALED` flag; their whole
  payload checksum is computed while streaming and patched into the header.
  Sealed checksums are validated by `chess_browser_cli verify` (default and
  `--deep`), not on every open (queries binary-search these files constantly).
* **Append-heavy files** rely on finer-grained checksums instead: every
  `games.dat` record ends with a 32-bit CRC seeded with its game id, and
  every `games.idx` entry carries a CRC over its first 16 bytes. Bit rot,
  and an entry pointing at another game's record, surface as a typed
  corruption error at read time, with the offending record or slot
  identified.
* **The games pair** additionally carries an optional sealed checkpoint
  (`games.ckp`): the xxh3-64 of every 4 MiB block of the sealed `games.dat`
  prefix plus the sealed `games.idx` length. Appends extend it incrementally
  (only the new tail is re-hashed) and rewrites recompute it wholesale; a
  present checkpoint only ever claims a prefix, so a crash between fsync and
  checkpoint update leaves a benign unsealed tail. `verify` validates the
  claims at every depth above structure-only, catching truncated tails and
  rot in regions no read path decodes; a missing, unreadable or stale
  checkpoint is permissive and rebuilt by the next write.

### Legacy header recognition

Pre-v4 databases use an 8-byte flat header (magic + one global `u16` version
at offset 4 + reserved zero). Detection classifies a stream as v4 only when it
is at least 32 bytes, carries magic, has epoch `1` at offset 4 and echoes
header size `32` at offset 10; every legacy version seen in the wild (1–3)
differs from the epoch value, so classification is unambiguous for real
databases. Legacy files are rejected on open with a typed version error
(`IncompatibleVersion`); the `status` command renders it with a pointer to
`chess_browser_cli migrate`.

Only the words 1–3 at offset 4 are classified as legacy. Any other word that
fails the v4 shape check can only be a layout epoch this build does not know,
so it is reported as `IncompatibleVersion` with `found > supported` (written
by a newer build) rather than as a legacy file: paths that drop legacy
derived data must never drop a newer one. **The next layout epoch must
therefore skip 2 and 3**, which are indistinguishable from the legacy v2/v3
flat headers.

## Game Storage

### games.dat

After the common header, `games.dat` holds variable-length records, one per
game, in no particular order: `games.idx` says where each game's record is.

```text
body_len  varint    LEB128, bytes of body (at most 16 MiB)
body:
  flags   u8        bit 0 = custom start position, bit 1 = text moves;
                    other bits must be zero
  [fen_len varint, fen bytes]          only with bit 0
  moves             without bit 1: one u16 move code per ply
                    with bit 1: (len u8, UCI text) per ply
crc       u32       low 32 bits of xxh3-64(body_len ‖ body, seed = game id)
```

* **Moves** are the next-move codes of the exact index (see
  [Exact segments](#exact-segments-component-version-3)): `from | to << 6 |
  promotion << 12`, exactly reversible to the UCI text. A game with any
  move that has no code (anything but plain lowercase UCI) stores all its
  moves as text instead, so every game reads back as imported. The ply
  count follows from the body length.
* **The standard starting position is not stored**; a game from any other
  position (`[SetUp "1"]`/`[FEN]`) stores its FEN.
* **No game id is stored.** The CRC is seeded with the id instead, so a
  record read for the wrong game fails its check like a damaged one does.

An average game of the reference database (79 plies) takes 166 bytes,
half the size of the v4 records (322 bytes, zstd-compressed where that
helped); all 9.8M of its games round-trip exactly, none needing text moves. Per-record compression no longer pays: zstd saves under 1 % on
move codes. Replaying a record needs no text parsing; boards apply each
code directly.

Every read path validates the CRC first; mismatched checksums, unknown
flags, invalid move codes and truncated records all surface as
`DatabaseCorrupt("…")` errors naming the record or offset.

### games.idx

One 24-byte entry per game in game-id order, after the common header:

| Bytes | Meaning |
| --- | --- |
| 0..8  | byte offset of the game's record inside `games.dat` |
| 8..16 | deduplication identity hash |
| 16..24| xxh3-64 CRC over bytes 0..16 |

Entry count is `(file_size − 32) / 24`. Random-access lookup reads one entry,
validates its CRC, seeks once into `games.dat` and decodes exactly one
record. Sequential readers (index rebuilds, record scans) follow the
entries too, seeking only where a record is out of place.

**`games.idx` is authoritative.** Offsets need not increase, and records
no entry points at are dead space:

* **Imports** append records and entries; abandoned appends roll back to
  the original lengths (and across crashes via the journal, see below).
* **Mainline edits** append the game's new record to `games.dat`, sync it,
  then rewrite the game's one entry in place. The old record stays behind
  as dead space; nothing else moves, so the edit costs one record instead of
  a rewrite of the whole pair.
* **Identity-only edits** (White/Black/year changed while the mainline
  stays put) patch the entry's hash column in place and re-CRC it, leaving
  `games.dat` untouched.
* **Purge and vacuum** rewrite the pair through synced temp files renamed
  over the originals, copying only records an entry points at: purge drops
  the deleted games and renumbers the survivors, vacuum keeps every game.
  Records are copied as stored, each checked against its CRC on the way
  (a renumbered record has its CRC re-sealed under its new id), so the
  rewrite fails on corruption rather than copying it on.

`maintenance_report` (`status`, the GUI's Storage section) reports the
bytes the dead records take.
The identity hash covers the initial position, players, year and mainline
moves. It deliberately excludes custom PGN tags so tag edits cannot silently
change dedup semantics.

## Metadata

`metadata.db` is SQLite (WAL mode). Tables:

* `metadata(game_id, white, black, white_elo, black_elo, event, site,
  date_year/month/day, round, result, moves, deleted, custom_tags,
  source_hash)` — one row per game. `custom_tags` (schema v1) stores
  non-standard PGN tags losslessly in original file order, so
  round-tripping a database through export never loses annotator tags, Elo
  variants, etc. Standard tags and `FEN` are excluded because they are
  represented elsewhere. Since schema v7 the value is a BLOB of records
  (`NULL` when there are none):

  ```text
  head   varint   (name code << 1) | numeric flag
  name   name code 0: varint length + UTF-8 bytes;
         otherwise the built-in name with that code (1 = ECO, 2 = Opening,
         … — the frozen list in metadata_codec.rs, append only)
  value  numeric flag set: varint of a canonical decimal (no sign, no
         leading zero); otherwise varint length + UTF-8 bytes
  ```

  Schema v6 stored a JSON array of `[name, value]` pairs instead. Readers
  accept both, telling them apart by SQLite storage class (TEXT vs BLOB). `source_hash` (schema v2)
  attributes the game to the registered import source whose bytes hashed
  (xxh3-64) to that value at import time; `NULL` means the game has no
  registered source — pasted or manually created games, games imported by a
  build without attribution, and games whose identity was later edited away
  (see below).
* `sources(file_hash, expected, partial)` — the per-file attribution ledger
  (schema v2; `partial` added in schema v4). `expected` counts the games
  file hash `file_hash` contributed. `partial` records that the *last*
  import which registered the file was cancelled before completion: the
  ledger only grows by games that were actually committed, so without the
  flag an aborted import would be indistinguishable from a complete one.
  The `ingested_files` text registry (below) remains the home of the source
  path and its import-time size/mtime; `sources` is the home of the game
  accounting.
* `annotations(game_id, tree)` — optional annotation trees: since schema
  v7 a zstd frame of the tree's JSON (about 9× smaller), before that the
  JSON text itself. Readers accept both.
* `is_standard_start`, `first_move_uci` columns on `metadata` (schema v5)
  with the partial index `idx_metadata_book_start` (`WHERE deleted = 0`):
  the opening book answers start-position queries with one indexed
  `GROUP BY` instead of an index scan. Legacy rows are filled by the
  `build-book-cache` maintenance task, which sets
  `book.start_backfilled` in `db_settings` when done.
* `external_ids(provider, external_id, game_id)` and
  `game_trackers(game_id, tracker_id)` (schema v6) — stable provider
  identities for tracked imports (incremental fetch, dedup) and many-to-many
  "tracked by" attribution, independent of the file-source ledger.
* `ops_journal(txn, op)` — sentinel rows written *inside* each operation's
  own SQLite transaction, proving that transaction committed even if the
  external journal file is ambiguous (see
  [Cross-File Transactions](#cross-file-transactions)).
* `db_settings(key, value)` — generic key-value store of per-database
  settings (schema v3). It holds `facts.gen`, the generation counter behind
  [`games.facts`](#per-game-facts-gamesfacts), and
  `book.start_backfilled`. Builds before v5 also stored an import
  compression level under `import.compression_level`; v5 ignores the key.
* Triggers `facts_gen_on_update` (after an update that changes `game_id`,
  `deleted`, `result`, `white_elo`, `black_elo` or `date_year`) and
  `facts_gen_on_delete` (after any row deletion) increment `facts.gen`. They
  are created idempotently on every open, without a schema version bump,
  and live in the database file, so every writer runs them — including
  older builds and hand-written SQL. Inserts are not tracked: game ids only
  grow, so new rows are noticed by count.

Schema evolution uses `PRAGMA user_version` (currently `7`). Versions 1–6
only add tables and columns: idempotent `ALTER TABLE` migrations apply them
on every open. Version 7 changes how two payloads are encoded, which
rewrites most rows, so it is never reached in place: a new database starts
at 7, and `migrate` rebuilds an older file into a fresh one (see
[Migrations](#migrations)). Until then a v6 file stays fully usable, since
readers accept both encodings and writers always use the compact one, and
opening never lowers the stamp. Metadata schema changes do not require a
binary format change; they are tracked as their own component.
The version is checked before any statement that writes: a `user_version`
above the build's own fails the open with `IncompatibleVersion` and leaves
the file untouched, so an older build never stamps its version over a newer
schema.
### Import-source presence (attribution ledger)

Every status/properties snapshot reports, for each registered source file,
how many of the games it contributed are still in the database — computed
entirely from `metadata.db`, with no access to the source file itself:

```sql
SELECT source_hash, SUM(deleted = 0), SUM(deleted = 1)
FROM metadata WHERE source_hash IS NOT NULL GROUP BY source_hash
```

Compared against the `sources.expected` ledger this yields, per file:
**live** (contributed and still present), **restorable** (contributed but
soft-deleted; a reimport restores them) and **missing** =
`expected − live − restorable` (contributed but purged, or edited into a
different identity; a reimport adds the original back). A file whose last
import was cancelled before completion additionally reports **partial**
(schema v4): the ledger only counts games that were actually committed, so
everything an aborted import did commit is live and reads as `missing == 0`
— the flag is the only signal that the source may still owe games. A reimport
finishing the source clears the flag. A file is
**untracked** when it has no ledger row — registered by an older build, or
never imported with attribution — and its presence cannot be reported until
it is reimported.

The ledger is maintained inside the same SQLite transaction as the game rows
it describes, so it can never drift from them:

* a newly imported game is attributed to the importing file, which gains one
  ledger slot;
* a reimport that *restores* a soft-deleted game attributes it only when the
  game had no owner yet (e.g. it was originally pasted), and each such game
  gains a slot; games owned by another file keep their owner;
* an identity-changing edit clears the game's attribution but keeps its
  slot — the slot stays open and the game reports as missing from its
  source until a reimport adds the original back;
* purging an attributed game removes its rows but keeps the slot open
  (reported as missing), so a reimport of the same file refills its slots
  without extending the ledger;
* imports of an already-tracked file hash only extend the ledger beyond the
  number of open slots they actually fill (the difference being games the
  hash never contributed before, e.g. after a cancelled partial import).

Registration without import (`register_source_file`, used when pasted text
is known to be a whole PGN file) creates no ledger row: the file is listed
but untracked until an import credits it.

### Registered source kinds

The registry key is a *content* digest of the source, so renaming a source
cannot defeat re-import detection:

* **PGN / CBH sources** — xxh3-64 of the file's bytes at import time.
* **cbdb sources** — a seeded digest (`CBDB_SOURCE_DIGEST_SEED`) over the
  sorted set of game identity hashes in the source's `games.idx`
  (`source_digest_from_path`). Databases mutate over time and reorganize on
  disk, so a byte hash of `games.dat` would treat every edit, vacuum or
  migration as a new source; the identity-set digest instead changes only
  when the game set changes, and two copies of the same database digest
  identically. It costs one `games.idx` read (~24 bytes per game) and no
  lock, so it is safe on databases open (even write-locked) elsewhere.

Whole-file transfers into a cbdb destination (a full PGN file, a whole CBH
database, or a whole cbdb database) attribute their games to the source's
ledger and register it. Before transferring, the same registry check the
direct PGN import performs decides a fast path
(`registered_source_is_complete`): when the source digest is registered and
*every* game identity it would transfer is still live in the destination,
the transfer is skipped entirely ("already ingested"). Missing games —
soft-deleted, purged, or edited into a new identity — do not qualify: the
transfer runs so it can restore/re-add them and refill the ledger slots.
The ledger alone cannot drive this decision reliably — a cancelled partial
import leaves `expected` short while everything it did persist is live (the
`partial` flag now marks that state, but only for imports aborted on builds
that record it) — so the identity set derived from the source itself is the
source of truth. Partial (selector/row-subset) transfers neither register nor
skip.

### Provenance propagation through cbdb transfers

A whole-cbdb transfer does not simply flatten provenance to the forwarding
database: the destination partitions the transfer by the per-game
`source_hash` recorded in the forwarding database and runs one attribution
scope per group (`BulkImport::begin_source_scope`/`end_source_scope`), so
each game is attributed — and each original source registered — exactly as
if it had been imported into the destination directly:

* games attributed to a registered source of the forwarding database are
  grouped under that source's registry key; the group registers the source
  with the *path recorded in the forwarding database's registry* and
  propagates its `partial` flag;
* a source whose ledger row is empty (`expected == 0`) contributed nothing
  to the forwarding database and is not propagated;
* games with no attribution (pasted or created in the forwarding database)
  or an unknown one (attribution whose registry entry was lost) form the
  forwarding database's own group under its identity-set digest — it
  registers only if that group contributed games or the digest is already
  tracked, so a forwarding database that merely passes other sources'
  games through is not listed;
* when one game arrives via two sources, the first group processed wins
  attribution; known-origin groups run before the forwarding database's
  own (deterministic hash order);
* sources whose registry path was lost attribute their games but are not
  listed (nothing to display);
* a cancel during the transfer registers the currently open group as
  partial, exactly like a cancelled direct import.

Provenance chains propagate transitively: a database w that was itself
imported into the forwarding database lists w in the destination, with the
path and partial state recorded there. Two caveats: a propagated cbdb
source is keyed by the identity-set digest as it was when the forwarding
database imported it — if that source has since changed, importing it
directly into the destination registers a second entry under the new
digest — and games imported before attribution existed (old builds) surface
as the forwarding database's own games.

## Position Indexes

Two derived, append-only indexes:

* **exact** (`positions/`) maps a 64-bit position hash to the games whose
  mainline ever reaches the position, and for each game the move it played
  from its first occurrence of the position. Postings are deduplicated per
  `(position, game)`: repetitions and in-game transpositions collapse into
  one entry, and no ply is stored.
* **mask** (`mask/`) maps a compact piece/color/square key (only 768 distinct
  values) to a compressed set of game ids. It answers "which
  games ever reached this piece-square configuration"; candidate games are
  replayed lazily to verify same-position matches, streaming in id order.

Each segment directory holds a `manifest`, the authoritative list of active
segments (atomic tmp+rename updates; missing segments repair themselves at
open, orphans are swept), and one `seg_NNNNN.dat` / `seg_NNNNN.idx` pair per
segment, both with sealed whole-payload checksums.

### Exact segments (component version 3)

Most positions of a large database are reached by a single game (94 % of
the keys of a 9.8M-game reference database, 98 % of a 2M-game one), so a
segment stores the two cases apart:

* **singles** — keys reached by one game: a dense table of `(key, game id)`
  entries in the `.idx`;
* **multis** — keys reached by several games: a table of `(key, group
  offset)` entries in the `.idx`, each pointing at a posting group in the
  `.dat`.

Both tables are sorted by key and bit-packed behind a **bucket directory**
over the key's top `b` bits (`b = floor(log2(len / 16))`, so buckets hold
16–32 entries; `b = 0` below 32 entries). The directory has `2^b + 1` `u32`
words, the index of each bucket's first entry, and an entry stores only the
`64 − b` key bits its bucket does not imply, followed by its payload (game
id: bits for the largest id; group offset: bits for the `.dat` length). A
lookup reads two directory words and binary-searches one bucket — one or two
cache lines — so exact segments need no key filter. Keys stay exact
(merges need them), and a key is never in both tables.

`.idx` payload, after the header:

```text
[single entries]    LSB-first bit stream, padded to whole 64-bit words
[multi entries]     same packing
[single directory]  (2^b + 1) × u32
[multi directory]   (2^b + 1) × u32
[single codes]      optional: one u16 next-move code per single
[footer]            72 bytes: entry counts, section offsets, largest game
                    id, directory/payload widths of both tables, flags,
                    magic "XIF3"
```

A multi group in the `.dat` is self-delimiting:

```text
varint n            games in the group (n >= 2)
varint d            distinct next-move codes (1 <= d <= n)
d × u16             the codes, ascending
ceil(n·w / 8) B     when d >= 2: each game's code as a w-bit index into the
                    codes (w = bits for d − 1), in game id order
n × varint          game ids, ascending, delta-coded (first absolute)
```

**Next-move codes** are `from | to << 6 | promotion << 12` (squares a1 = 0 …
h8 = 63; promotion 0 none, then n b r q k), exactly reversible to the stored
UCI text, including 960-style castling (`e1h1`). `0` means the game ends in
the position, `0xFFFF` that the move is not stored (anything that is not a
plain lowercase UCI move, and singles of compacted segments). Segments
written by appends — imports, rebuild flushes, incremental syncs — carry the
code of every single as well, so merging them loses nothing; compaction
output drops single codes (2 bytes per single, about a fifth of the index),
and a single that later merges into a group contributes `0xFFFF`.

Consumers that need the move (the opening book) aggregate stored codes
directly and replay only the games whose code is `0xFFFF` up to their first
occurrence of the position. While a full rebuild is pending
(`positions.dirty`) stored codes are ignored and every posting is replayed
and verified, as before; tombstones already hide the postings of games
edited since they were indexed. Position search and the other id-only
consumers read ids alone.

Readers map each segment once per database handle and keep the maps for
later queries; a handle drops its maps before it deletes segment files
(compaction, reset), since Windows cannot delete a mapped file.

### Mask segments (component version 2)

Each key maps to a set of game ids, split by the id's high 16 bits into
chunks of 65,536 ids. Each chunk is stored as whichever container is
smallest, Roaring-style: a sorted array of low halves (sparse chunks), a
65,536-bit bitmap (dense chunks), or a list of runs (consecutive ids).
Intersecting keys is then a merge of arrays or a word-wise AND of bitmaps,
and union (compaction) works the same way.

```text
.dat  32-byte header, then one block per key (ascending):
      containers u32
      containers × (high u16 | kind u16 | games − 1 u16 | runs u16)
      payloads, in directory order:
        array   games × low u16, ascending
        bitmap  1024 × u64
        runs    runs × (start u16 | length − 1 u16)
.idx  32-byte header, then one 24-byte entry per key (ascending):
      key u16 | reserved u16 | games u32 | offset u64 | length u64
```

A container is runs when they take fewer bytes than both the array and the
bitmap, otherwise an array when it is at most 8 KiB, otherwise a bitmap.
Decoding validates container order, kinds, bounds, ascending arrays and
counts. On a 2M-game sample of the reference database the compacted index
went from 209 MB (v1: delta-varint id lists) to 129 MB, and selective
multi-key queries got 8–25 % faster end to end (verification replay
dominates broad ones).

* `seg_NNNNN.flt` — optional presence bitmap (`MB1` magic, 96 bytes over
  the 768 possible keys), zero false positives. It proves absence before
  the `.idx` is touched; a missing or malformed filter is permissive.
  Filters are written with every new segment, refreshed when compaction
  merges segments, and backfilled by `compact` when missing.

Mask v1 segments are dropped when the database opens and the index is
rebuilt lazily, like any derived data of an older component version.

### Incremental maintenance

Mainline edits do not flag full rebuilds anymore. Instead:

1. The edited game id is appended to `index_dirty_ids` and recorded in
   `index_tombstones` as `(game_id → VALID_FROM_NONE)`.
2. Query-time filtering drops tombstoned postings immediately, so stale
   positions disappear without waiting for re-indexing.
3. The next board search replays **only the queued games** and appends their
   fresh postings as delta segments (one pass serves both indexes); the ids'
   tombstone entries are promoted to `(game_id → new_segment_id)`, so older
   segments keep being filtered while the fresh postings are served.
4. The next successful segment compaction physically removes shadowed
   postings (per-generation filtering during the merge) and clears the
   tombstone file.

When the pending queue exceeds `max(10_000, games/10)`, the incremental path
defers to a classic full rebuild, which beats unbounded tombstone filtering at
scale. Full rebuilds triggered by a per-index marker (`reindex --force`) and
by purge clear both maintenance lists; rebuilds triggered by the legacy
combined `indexes.dirty` marker leave them in place — tombstones keep
filtering until the next successful compaction removes them.

Full-rebuild dirty state remains per-index via `positions.dirty` /
`mask.dirty`; the legacy root-level `indexes.dirty` marker is still honored
for both.

## Per-game facts (`games.facts`)

Aggregations over millions of games (the opening book) need four facts per
game: the soft-delete flag, the result and both ratings. `games.facts` holds
them, plus the year, as one fixed-width row per game id, so the book reads
an array instead of querying SQLite for every game that reached a position.
The file is derived from `metadata.db` and never authoritative: when it is
missing, stale or unreadable, readers rebuild it or ask SQLite.

```text
[32-byte header]   component 4, version 1, unsealed (patched in place)
[generation u64]   the facts.gen value the rows reflect
[rows u64]         game ids covered: 0 .. rows
rows × 8 bytes     white Elo u16, black Elo u16, year u16 (0 = none),
                   result u8 (metadata code; 0 NULL, 4 any other value),
                   flags u8 (bit 0 row present, bit 1 deleted)
```

The file is current when its generation equals `facts.gen` and it covers
every game id. Readers check both on use: a matching generation with too few
rows is extended in place (rows appended, then the prefix updated), anything
else is rebuilt in full from one SQLite read transaction (temp file and
rename; ~1.5 s per 10M games). Both run under `games.facts.lock`. Writers,
which hold the exclusive database lock, patch the rows they change (delete,
restore, tag edits) right after their SQLite commit and stamp the new
generation, so routine edits never force a rebuild; changes they do not
patch (filtered bulk deletes, journal replays, hand-written SQL) are caught
by the generation. Purge renumbers every id and removes the file.

### Index recovery

On open, the manifest is validated against the segment files: missing files
are dropped from a repaired manifest, unreferenced segment files (including
stale `.flt` sidecars) are removed, and either outcome marks the affected
index for rebuild. Segments whose payload version predates the current
component version (readers of a newer build encountering, say, exact
segments from the older per-occurrence encoding) are dropped wholesale the
same way: the index is derived data, so the open succeeds and the next
query rebuilds lazily from the games pair. The rebuild marker is written
before any segment is removed, by whoever opens the index (`verify`
included), so neither a crash nor a caller that only reads can leave
an emptied index that reports itself up to date. Both the `.idx` and `.dat`
headers of every segment are classified before anything is touched: a
segment written by a **newer** build (higher component version or an
unknown layout epoch, in either file) fails the open with
`IncompatibleVersion` and the whole index directory is left as it is. A
manifest line this build cannot parse fails the open the same way, instead
of being skipped and having its segments swept as orphans. Compaction publishes the new
manifest before deleting old segments, so an interruption always leaves one
valid manifest plus harmless orphans. Missing required components
(`games.dat`, `games.idx`, `metadata.db`, `positions/`, `mask/`) or
malformed segment contents are reported as database corruption rather than
auto-repaired away.

## Concurrency and Locking

Cross-process access is guarded by `db.lock` using advisory locks (POSIX
`flock`, `LockFileEx` on Windows):

* **readers** hold a shared lock for the lifetime of their database handle —
  any number may browse concurrently;
* **writers** (import, edit, create/delete/restore/purge, reindex) hold an
  exclusive lock, so there is never more than one writer. `migrate` is the
  exception: it is serialized by `indexes.lock` — the same advisory lock as
  lazy rebuilds — and does not take `db.lock`.

Mutating methods additionally assert writer mode, turning accidental misuse of
a read-only handle into a clear error instead of silent corruption. Locks are
released by the kernel when a process dies, so crashed writers never leave
stale locks. Lazy index work triggered from readers (incremental syncs, lazy
full rebuilds) is serialized separately by `indexes.lock`.

Readers observe snapshots through atomic renames; POSIX keeps replaced files
alive for open handles. Windows rename-over-open-file semantics remain a known
caveat: compaction deletes replaced segments best-effort, and so does the
open-time sweep (another process may still map an old segment); failures
leave harmless orphans that a later open removes. A facts rebuild that cannot
replace a mapped file fails, and the query falls back to SQLite.

## Cross-File Transactions

Operations that span SQLite and the binary files (ingest batches, single-game
creation, edits, purge, vacuum) follow a strict ordering recorded in
`ops.journal` (JSON lines: `{txn, op, phase, data}`):

1. `begin` — operation identity plus undo anchors (e.g. current file lengths,
   journaled tags/annotation payloads for redo); an edit (`edit-relocate`)
   records the game's old `games.idx` entry and the `games.dat` length, a
   pair rewrite (`rewrite-pair`) the deleted ids and the game count, which
   fix the renumbering;
2. binary writes complete **and are fsynced** → `binaries` phase for
   ingest and edits; a pair rewrite records `prepared` once both temp files
   are complete, before the first rename;
3. SQLite work runs in one transaction whose last statement inserts a
   sentinel row into `ops_journal(txn, op)`; commit (a `sqlite` phase entry
   marks the fact);
4. derived steps (index deltas / dirty markers) complete;
5. `commit` phase — the journal file is then removed.

Because binaries are durable before SQLite commits, an interrupted operation
is classified at open time (under a temporary exclusive lock) and resolved:

* **SQLite never committed** → ingest undo: truncate `games.dat`/`games.idx`
  back to the anchored lengths and delete deterministic temp leftovers. An
  edit without its `binaries` phase is undone the same way: its old entry
  is written back and `games.dat` truncated to the journaled length; with
  the phase, recovery *redoes* the SQLite writes from the journaled payload
  and writes the sentinel. A pair rewrite without `prepared` deletes its
  temps; with it, recovery completes whichever renames are missing, drops
  the checkpoint, and for a purge flags the indexes dirty and replays the
  metadata renumbering. (Builds before v5 journaled edits as `edit` and
  purges as `purge`, rewriting the pair; their recovery is kept for
  journals those builds left behind.)
* **SQLite committed** → finish forward: missing index work degrades to a
  dirty marker.

In every case rerunning recovery is safe, and a torn trailing journal line is
treated as end-of-log.

## Integrity Verification

`chess_browser_cli verify <db>` opens the component files read-only and mutates
nothing. It checks:

* header validity of every binary file (magic, epoch, component, version);
* structural validation of `games.idx`: entry CRCs and offsets inside
  `games.dat`;
* sealed payload checksums of all segment files;
* sealed block checksums of the `games.ckp` checkpoint, when one is present.
  Missing `games.dat`/`games.idx` abort with an error rather than a report
  entry, and missing index directories are simply skipped: required-component
  presence is enforced at open time (see
  [Index recovery](#index-recovery)).

`--deep` additionally decodes every game record through its entry —
verifying each record CRC and move code and reporting the offending record
on mismatch — checks that no two entries share a record, and reports
checked record/entry counts.

## Deletion and Purge

Deleting a game flips its SQLite `deleted` flag: cheap, reversible, and
postings remain but are filtered from results. Purge physically rewrites
`games.dat`/`games.idx` (renumbering survivors contiguously and dropping the
dead records edits left), removes metadata rows under the journaled
transaction, vacuums, clears the maintenance lists
(renumbering invalidates them wholesale), and rebuilds both indexes. Purge is
explicit precisely because its cost is proportional to database size. Its
rewrite streams (memory stays at one record), and explicit rebuilds and
purges end with a full index compaction (see
[Position Indexes](#position-indexes)): rebuilds of large databases flush
hundreds of segments, and every exact lookup searches each one. Purge also
removes `games.facts` (every id moves), which the next reader rebuilds.
Attributed games keep their source file's ledger slot open when purged, so
the source's presence reports them as missing and a reimport of that file
restores them without extending the ledger.

Vacuum (`chess_browser_cli vacuum`, the GUI's Vacuum task) reclaims the
dead records without deleting anything: when there are any, it rewrites the
pair keeping every game under its id, so no index, facts row or SQLite row
changes. It then vacuums `metadata.db`.

## Migrations

`migrate` upgrades **v3 and v4** databases to v5 in one run
(`MIN_MIGRATABLE_VERSION = 3`). v1/v2 databases predate the current storage
code and must be re-imported from PGN. Databases written by a newer build
are rejected with an upgrade hint rather than guessed at. An operation left
unfinished by the older build is recovered first, the way opening the
database would.

The migrator converts records without replaying games:

1. **Games pair**: stream the old records — v3 flat records (id + FEN +
   UCI text), or v4 records (zstd-compressed or raw, CRC-checked, read
   through the v4 entries) — into v5 records with the same ids, and write
   a fresh `games.idx` from their offsets paired with the old hash column.
   Both temp files are fsynced, and the checkpoint removed, before the two
   renames (`games.dat` first); a crash between the renames leaves "current
   dat + older idx", which the next run detects and heals by rebuilding the
   index from the new dat and the old hashes. On the reference database
   (9.8M games) `games.dat` shrinks from 3.16 GB to 1.63 GB.
2. **Index segments** (v3 only): legacy segments of both indexes are
   dropped and the index flagged stale (`positions.dirty`, `mask.dirty`)
   instead of reheaded — derived data never justifies a byte-level
   migration. The next board search rebuilds them lazily from the
   rewritten games pair. A v4 database's segments (exact component version
   2, mask component version 1) are dropped the same way when it is first
   opened after the migration.
3. The checkpoint is rebuilt over the new pair.
4. **`metadata.db`** below schema v7 is rebuilt: the old file is brought up
   to schema v6 and its WAL checkpointed into it, then every table is
   copied into `metadata.db.tmp` (custom tags and annotations converted
   on the way, in chunks of 100,000 game ids with progress and
   cancellation), the indexes are built, and the copy is fsynced and
   renamed over the original once the old WAL is confirmed empty. Tables
   this build does not know are copied from their own definitions. A run
   that stops before the rename leaves the original untouched; the next
   run deletes the leftover temp file. The new file has no free pages. On
   the reference database `metadata.db` went from 4.32 GB to 2.71 GB in
   about a minute: annotations 586 → 66 MB, custom tags 957 → 323 MB.

Migration replaces files, so it takes the exclusive database lock without
waiting and fails while the database is open anywhere. Game ids do not
change, so `games.facts` stays valid. The v4 → v5 conversion is the only
step that reads v4 records; the rest of the code knows only the v5 layout.

**Compatibility rules** (what each build does with files it did not write):

| Found on open | Games pair | Index segments | `metadata.db` |
| --- | --- | --- | --- |
| Older (legacy v3) | `migrate` | dropped, rebuilt lazily | upgraded on open to v6; `migrate` rebuilds |
| Older component version | `migrate` | dropped, rebuilt lazily | upgraded on open to v6; `migrate` rebuilds |
| Newer component version | open refused | open refused, files kept | open refused |
| Unknown layout epoch | open refused | open refused, files kept | — |

"Open refused" surfaces as `IncompatibleVersion { found, supported }` with
`found > supported`; the GUI reports it as "created by a newer version"
instead of offering an upgrade. A v4 build refuses a v5 games pair this way
(component version 2), so it never misreads the new records. All stages run
under exclusive locks and are resumable by simply rerunning
`chess_browser_cli migrate`.

## Key Decisions and Tradeoffs

- A directory format allows multiple coordinated files and independent
  metadata/index representations while remaining easy to copy as one unit.
- Self-describing headers with per-component versions buy painless partial
  evolution at the cost of a slightly larger fixed header on every file.
- Per-record/per-entry checksums trade ~12 bytes per game for immediate,
  precisely located bit-rot detection; sealed segment checksums cover the
  immutable index payloads without taxing query latency, and a block-chained
  `games.ckp` checkpoint closes the remaining gap for lost tails and
  never-decoded regions.
- Two-byte move codes and an implied standard start make a game record about
  as small as compressing it would, without a decompression step on every
  read or a compression level to choose. Text moves remain as a per-record
  fallback, so no game is ever refused or altered for its notation.
- Relocatable records (an authoritative `games.idx`) make a mainline edit
  cost one appended record; the price is dead space until a vacuum or purge
  rewrites the pair.
- Binaries-first ordering plus a small intent journal gives real crash
  consistency across SQLite and flat files without a heavyweight WAL layer.
- Single-writer/multi-reader locking matches SQLite WAL ergonomics for the
  GUI's multi-window usage while keeping enforcement simple.
- Append-only position segments plus generational tombstones make imports
  fast, edits cheap (one replayed game instead of millions), and leave
  physical cleanup to amortized compaction.
- Soft deletion stays cheap; explicit purge pays for compaction and id
  remapping, journaled so even it cannot half-apply.

## Potential Improvements

Remaining ideas, roughly in order of expected value:

- Elias–Fano coding of the exact singles table: about 4 bits per key less
  than the bucketed layout (≈ 6 % of the index), at some lookup cost.
- Interned player, event and site names (`metadata` holding ids into a
  names table): about 0.8 GB less on the reference database and much faster
  substring filters, but name-sorted game lists need a names-first query
  plan to stay fast. On a 2M-game sample a plain join made the first page
  sorted by White 20× slower (0.2 s → 4.4 s), while walking names in order
  made it 0.002 s, but only when most rows match the filter. Worth doing
  together with a planner that picks between the two.
- Hardened Windows story for concurrent rename/orphan cleanup.
- Reader-writer fairness tuning (writer starvation guards) if long-running
  read sessions become common.

## Format Changelog

### v5 — compact relocatable game records, exact index v3, mask index v2, games.facts, metadata v7

Game data and game index component versions 1 → 2, exact-index component
version 2 → 3, mask-index component version 1 → 2, new component 4
(`games.facts`), metadata schema 6 → 7, format era 4 → 5. v4 databases need
`migrate` (the GUI's Upgrade format), which converts the games pair and
rebuilds `metadata.db`; both indexes are dropped as stale and rebuilt, and
the facts file is built when first needed. v4 builds refuse v5 databases.

- **Mask index v2**: each key's game ids are a compressed set (per 65,536-id
  chunk an array, a bitmap or runs) instead of a delta-varint list, so
  multi-key queries intersect sets directly. 38 % smaller on a 2M-game
  sample. See [Mask segments](#mask-segments-component-version-2).
- **Metadata schema v7**: custom tags as compact records with built-in tag
  names and numeric values, annotation trees as zstd-compressed JSON, and a
  fresh file without free pages. 37 % smaller on the reference database.
  Readers still accept v6 payloads, so a v6 file keeps working until it is
  migrated.

- **Compact game records**: two-byte move codes (UCI text only for moves
  without a code), no stored standard starting position, no stored game
  id or move count, a varint length and a 32-bit CRC seeded with the game
  id. On the reference database the average record went from 322 to
  about 166 bytes.
- **Relocatable records**: `games.idx` is authoritative and its offsets
  may point anywhere. A mainline edit appends one record and rewrites one
  entry instead of rewriting the whole pair; vacuum and purge reclaim the
  dead records. Edits are journaled as `edit-relocate`, pair rewrites as
  `rewrite-pair`, whose `prepared` phase lets recovery finish a rewrite
  interrupted between its two renames (a purge interrupted there could not
  be recovered before).
- **Compression removed**: the per-database import compression level
  (`db_settings` key `import.compression_level`), the CLI's
  `--compression-level` and `set-compression-level`, and the GUI's import
  defaults section are gone; the GUI's Storage section shows record stats
  and reclaimable space instead.

- **Single-game positions in their own table**: keys reached by one game
  are `(key, game id)` entries packed behind a bucket directory, with no
  `.dat` group. Shared positions keep posting groups. On a 2M-game sample
  of the reference database the compacted index shrank from 1.52 GB
  (including its bloom filter) to 1.16 GB.
- **Bucket directories replace the front-coded fence table and the bloom
  filter**: a miss costs one or two cache lines, so exact `.flt` sidecars
  are gone. Group offsets are sized to the `.dat`, lifting the 4 GiB limit.
- **Next moves in the index**: each posting of a group carries the move its
  game played from the position (a per-group code dictionary plus a few
  bits per game). The book aggregates those codes instead of reading and
  replaying every game: on the 2M-game sample, 1.e4 went from 2.2 s to
  0.05 s and the starting position from 1.25 s to 0.1 s, with identical
  output.
- **`games.facts`** mirrors deletion flag, result, ratings and year per
  game id, kept current by SQLite triggers on a generation counter and by
  writer-side patches; the book reads it instead of querying SQLite in
  900-id chunks.
- **Book start position**: the v5 metadata columns remain the answer while
  the index has edits waiting for re-indexing or a rebuild pending;
  `book_start_ready` is now also true when the index can answer, so
  databases without the backfill no longer block the explorer.
- Compaction also removes the filter sidecars of the segments it merged
  (earlier builds left them for the next open's sweep), and the open-time
  orphan sweep is best effort.

### Forward-compatibility guards (no format change, within v4)

No on-disk layout changed. Builds from here on refuse, rather than damage,
databases a newer build wrote:

- An unknown header word at offset 4 is reported as a newer layout epoch,
  no longer misread as a legacy file (which the index open path deletes).
- Index opens classify both halves of every segment first and refuse the
  open, touching nothing, if any is newer; an unparseable manifest line
  likewise fails the open instead of orphaning its segments.
- `metadata.db` opens check `user_version` before writing anything.
- Record rewrites (edit, purge) stream and copy untouched records as
  stored bytes, so edits no longer recompress the whole database at the
  default level and purge no longer loads every game into memory. Records
  behind an edited game had their embedded id field shifted by one in
  earlier builds (readers address games by `games.idx` slot, so this was
  never visible); the next rewrite re-seals them with the right id.
- Exact filter probes and key-directory lookups map their files instead of
  reading the whole filter per lookup.

### Exact index v2 — deduplicated varint postings, blocked key directory

Exact-index component version 1 → 2 (format era stays v4: the change is
one component's payload layout; mask, games pair and metadata are
untouched). Existing databases self-heal: opening a database whose exact
segments carry the old encoding drops them and flags `positions.dirty`, so
the next board search rebuilds the index lazily. `migrate` (v3 → v4) drops
legacy exact segments the same way.

- **Per-`(position, game)` postings**: the index no longer stores a 6-byte
  `(game_id u32, ply u16)` posting per position occurrence. Each hash group
  is the set of distinct games reaching the position, encoded as one
  ascending delta-varint run (first id absolute). Within-game repetitions
  and transpositions collapse to a single posting, and the 2-byte ply field
  is gone entirely: consumers that need a ply (opening book, position
  search) replay matched games to their first occurrence of the hash — the
  book already replayed and hash-verified every posting, so results are
  unchanged except that the counted continuation for a repeating game is
  now its deterministic first occurrence instead of an arbitrary one, and
  position search reports one match per game.
- **Blocked key directory**: `.idx` entries shrank from a flat 16-byte
  `(key u64, offset u32, count u32)` array to a front-coded blocked layout
  (128 delta-varint `(key, offset)` pairs per block, plus a fence table and
  footer) with two-level lookups; group extents replace stored counts.
- **Bloom filters tightened**: 12 bits/key rounded to the next power of two
  became a plain 10 bits/key bitmap (k = 4, ≈1.2 % FPR — a false positive
  only costs one failed directory lookup), cutting filter bytes by ~40 %.
- **Open-time healing**: any exact segment whose component version is older
  than the running build's is deleted at open (manifest repaired, index
  marked dirty) rather than failing the open, mirroring the missing-file
  repair.

### games.ckp checkpoint, compression defaults, filter backfill (additive, within v4)

No binary component changes, so the format era stays v4: the additions below
are sidecars, metadata rows, or encode-time choices that older v4 builds
ignore and newer builds recreate or treat permissively whenever they are
missing.

- **Block-chained checksums**: `games.ckp` records the xxh3-64 of every
  4 MiB block of the sealed `games.dat` prefix plus the sealed `games.idx`
  length. Appends extend it incrementally (only the new tail is re-hashed);
  rewrites (edits, purge, migration) recompute it while streaming the fresh
  files; journal recovery drops it whenever the pair was truncated or
  replaced. `chess_browser_cli verify` validates the claims at every depth
  above structure-only and reports the offending block offset.
- **Compression level defaults**: imports without an explicit per-import
  override use the level stored in the new `db_settings` metadata table
  (schema `user_version` 3, added idempotently on open; no `migrate` run
  needed and older v4 builds simply never populate or read it). The CLI
  sets it with `set-compression-level` and overrides per import with
  `--compression-level`; the GUI edits it in the database properties
  dialog. The level is not persisted per record — records carry only a
  "compressed" flag, so levels mix freely within one database.
- **Filter backfill**: `chess_browser_cli compact` and the post-import
  background maintenance regenerate missing `seg_NNNNN.flt` key filters
  instead of only writing them at segment creation; `verify` stays
  read-only and simply tolerates their absence as before.

### Metadata schema v2 — import source attribution (additive, within v4)

Metadata schema `user_version` 1 → 2. No binary component changes, so the
format era stays v4: databases self-upgrade on open through the idempotent
metadata migration, no `migrate` run is needed, and older v4 builds continue
to read and write such databases (they simply never populate the new
columns, leaving files they import untracked).

- **Per-game attribution**: new nullable `metadata.source_hash` column
  naming the registered import source (xxh3-64 of the file's bytes at
  import time) each game came from. Cleared when an edit rewrites the
  game's identity.
- **Per-file ledger**: new `sources(file_hash, expected)` table counting
  the games each registered source contributed. Together with the
  `deleted` flag this yields live/restorable/missing presence per source
  from `metadata.db` alone — replacing the old flow of re-parsing every
  source PGN file (which was slow and useless once a source file had been
  deleted from disk). Sources predating the upgrade have no ledger row and
  report as *untracked* until an import of their file persists a game
  (adds or restores one); a reimport that is rejected wholesale by the
  already-ingested fast path leaves them untracked.
- **Paste flow**: importing pasted text can now name the PGN file it came
  from, attributing the games and registering the source in one step.

### v4 — self-describing headers, integrity, transactions, incremental indexes

Era constant `CURRENT_VERSION = 4`; migratable from v3.

- **Header**: 8-byte flat header replaced by a 32-byte self-describing header
  carrying `layout_epoch` (new axis, starts at 1), `component_id`,
  `component_version`, `header_size`, flags and a payload checksum. Every
  binary file — including `games.idx`, previously bare — now has one.
- **Independent component versioning**: components (game data / game index /
  exact index / mask index) declare their identity and version per file;
  component-only changes no longer force global bumps or rebuilds.
- **Integrity**: per-record xxh3-64 CRCs in `games.dat`; `games.idx` entries
  grew 16 → 24 bytes with a CRC column; segment `.dat`/`.idx` payloads are
  sealed with whole-payload checksums. New `verify [--deep]` command.
- **Compression**: optional per-record zstd (level 3) behind a flag byte with
  a raw fallback for small/non-shrinking payloads.
- **Transactions**: `ops.journal` write-ahead intent log spanning SQLite and
  binaries with fsync-before-commit ordering, sentinel rows in the new
  `ops_journal` table, and undo/redo recovery at open.
- **Concurrency**: `db.lock` shared/exclusive model replacing implicit
  single-process assumptions; writer-mode assertions on mutating APIs.
- **Custom PGN tags**: new `custom_tags` JSON column (metadata schema
  `user_version` 1) preserving non-standard tags losslessly through import,
  edit and export; identity hash intentionally unchanged.
- **Incremental indexes**: mainline edits append to `index_dirty_ids` +
  generation-based `index_tombstones` instead of triggering full rebuilds;
  searches fold in delta segments lazily; compaction prunes shadowed
  postings. Full-rebuild markers retained for repair/purge paths.
- **Query performance**: mmap-backed mask id streaming (segment files of at
  least 64 KiB) with buffered fallback elsewhere; optional per-segment key
  filters (`seg_NNNNN.flt`: exact bloom, mask presence bitmap) consulted
  before binary search.
- **Migration**: `chess_browser_cli migrate` upgrades v3 in place by rewrapping
  records/indexes and reheading segments; index contents survive, so no
  rebuild follows. v1/v2 remain re-import only.

### v3 — packed indexes

Era constant bumped when the packed encodings below shipped
(`MIN_MIGRATABLE_VERSION = 3`; the migrator treats everything except the mask
index as unchanged).

- **Mask index repacked**: the per-occurrence postings of v2 became one
  deduplicated group per piece-square key — game ids sorted ascending and
  delta-varint encoded, with no ply stored. Same-position verification moved
  to query-time replay of candidate games. A static rook now contributes one
  id instead of one posting per ply.
- **Exact index tightened**: `.idx` entries dropped from a 24-byte padded
  struct (`hash u64, offset u64, count u32, pad`) to packed 16 bytes
  (`offset` narrowed to `u32`), and postings shrank from 8 to 6 bytes by
  storing the ply as `u16`.
- **v2 → v3 migration**: deleted stale mask segments, rewrote the 8-byte
  headers of retained files, and flagged the mask index dirty so its next
  board search rebuilt it lazily. Databases whose exact segments predate the
  packed layout cannot be migrated safely and are re-imported instead.

### v2 — piece-square mask index

- Added the `mask/` directory: a second segment-based index keyed by the
  16-bit piece/color/square key, sharing the exact index's segment, manifest
  and header machinery. Postings reused the 8-byte `(game_id u32, ply u32)`
  shape of the exact index and were stored per occurrence, including every
  ply of every unmoved piece.
- Exact-position index and games pair unchanged from v1.

### v1 — original engine layout

- `games.dat` / bare 16-byte-entry `games.idx` games pair plus a single
  `positions/` segment directory (manifest, sorted dat/idx pairs, 8-byte
  postings, 24-byte padded index entries), all under the flat 8-byte header.
- Predates metadata-side conveniences of later eras; layout incompatible with
  everything above. Not migratable — re-import from the source PGN files.
