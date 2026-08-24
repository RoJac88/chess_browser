# Chess Browser Database Format

Chess Browser Database (CBDB) is the native database format used by Chess
Browser. A database is a directory whose recommended root-folder suffix is
`.cbdb`. The suffix is a naming convention, not part of format detection:
older databases with extensionless directory names remain valid and are
opened by inspecting their contents.

## Root Layout

The root directory contains the following components:

```text
name.cbdb/
├── games.dat
├── games.idx
├── metadata.db
├── ingested_files             (optional)
├── indexes.dirty              (legacy dirty marker, still honored)
├── positions.dirty            (optional per-index dirty marker)
├── mask.dirty                 (optional per-index dirty marker)
├── indexes.lock               (advisory rebuild lock)
├── positions/
│   ├── manifest
│   └── seg_NNNNN.{dat,idx}
└── mask/
    ├── manifest
    └── seg_NNNNN.{dat,idx}
```

`games.dat` is the authoritative game payload. `games.idx` provides fixed-size
random-access entries into it. `metadata.db` is a SQLite database containing
searchable tags, deletion state, and optional annotations. The two index
directories contain derived position-search data.

The ingested-file registry records hashes and source paths for imported PGN
files. The dirty marker and rebuild lock are operational files and can be
recreated or removed by normal database maintenance.

## Versioning

Binary files begin with an 8-byte little-endian header:

| Bytes | Meaning |
| --- | --- |
| 0..4 | ASCII magic `CBDB` |
| 4..6 | unsigned 16-bit format version |
| 6..8 | reserved unsigned 16-bit field, currently zero |

The current binary format version is `3` (`core/src/format.rs`). `games.dat`
and every binary index segment use this header. Readers reject an unknown
magic value and fail explicitly when the version is not the supported version.

Metadata-only schema additions are handled by SQLite migrations in
`metadata_db.rs`; they do not automatically require a binary format version
change. Changes to binary record or index encoding increment the format
version and define an explicit migration policy. Version `3` changed only the
`mask` index encoding; `chess_browser migrate` upgrades a version-`2` database
in place by deleting stale mask segments, rewriting headers, and marking the
mask index dirty for its next lazy rebuild. Older versions are not migratable
and must be re-imported from a PGN source.

## Game Storage

`games.dat` starts with the common header, followed by variable-length records.
Each record contains:

1. Game id, `u32` little-endian.
2. Initial FEN byte length, `u16`, followed by UTF-8 FEN bytes.
3. Move count, `u16`.
4. For each move, a one-byte UCI string length followed by UTF-8 UCI bytes.

`games.idx` has one 16-byte entry per game, in game-id order:

1. Data-file byte offset, `u64` little-endian.
2. Deduplication identity hash, `u64` little-endian.

The fixed index makes individual game lookup inexpensive while keeping the
payload compact. Variable-length records mean editing a mainline generally
requires rewriting the data/index pair. New games are appended in batches, and
an abandoned append is rolled back to its original file lengths.

## Metadata

`metadata.db` stores one row per game in `metadata`, including players, Elo,
event, site, date, round, result, move count, and a soft-delete flag. Optional
annotation trees are stored as JSON in `annotations`. SQLite indexes cover
players, events, Elo values, and dates.

The database uses the game identity hash for import deduplication. The identity
includes the initial position, players, year, and mainline moves. Custom PGN
tags are not retained in the native metadata roster.

## Position Indexes

There are two derived, append-only indexes:

- `positions` maps a 64-bit position hash to `(game_id, ply)` postings.
- `mask` maps a compact piece/color/square key to a sorted, deduplicated set
  of game ids.

Each segment has a header, a sorted `.dat` posting stream, and a sorted `.idx`
file. Index entries store a key, posting offset, and posting count. Queries
binary-search each segment and merge the matching postings.

The exact index stores each posting as `game_id` plus `u16` ply. The mask
index stores no ply at all: for each key, game ids are sorted ascending,
deduplicated, and delta-varint encoded into one group. The mask therefore
answers "which games ever reached this piece-square configuration" cheaply —
a position repeated across many plies of a game contributes one id instead of
one posting per occurrence. Because the stored ids are candidates rather than
proofs, a same-position query replays each candidate game to verify that the
exact position actually occurs; this verification is lazy and streams games in
id order so it can stop at the first page of results.

The indexes are derived rather than authoritative because mainline edits and
deletions would otherwise require expensive in-place updates. Mainline edits
mark the affected indexes dirty; the next query against a dirty index rebuilds
it from all stored games, or an explicit rebuild can be requested through
`chess_browser reindex` (CLI) or the database properties dialog (GUI). An
advisory lock serializes concurrent rebuilds. A successful rebuild clears the
marker, while a failed or interrupted rebuild leaves it in place so the next
attempt retries.

Dirty state is tracked per index with `positions.dirty` and `mask.dirty`
marker files. The legacy root-level `indexes.dirty` marker from older
databases is still honored for both indexes and is cleared alongside the
specific marker after a successful rebuild.

### Index Recovery

The `manifest` in each index directory is the authoritative list of active
segments. On open, Chess Browser checks that every listed segment has both its
`.idx` and `.dat` files. Missing segment files are removed from the active
manifest, and the repaired manifest is written atomically. The database is
then marked dirty so the indexes can be rebuilt from the authoritative game
data before the next position query.

Segment files not referenced by the manifest are orphaned files. They are safe
to remove and are cleaned up during database open. Recovery preserves the game
data and metadata; rebuilding the derived indexes may still be expensive.

Index compaction writes a complete replacement segment and publishes its new
manifest before deleting old segments. If compaction is interrupted, the
database therefore retains either the old valid manifest or the new valid
manifest. Any old files left behind are harmless orphans and can be cleaned
up on a later open.

Automatic recovery is not possible when required database components are
missing, including `games.dat`, `games.idx`, `metadata.db`, `positions/`, or
`mask/`. Invalid segment headers or malformed segment contents also require
restoring the database or rebuilding it from a valid source. These conditions
are reported as database corruption rather than as a missing database file.

## Deletion and Compaction

Deleting a game initially changes only its SQLite metadata row. This makes
deletion cheap and preserves the record for restoration. Position queries may
still produce postings for a soft-deleted game, but normal game access filters
it out.

Purging physically rewrites `games.dat` and `games.idx`, removes deleted
metadata and annotations, renumbers surviving game ids contiguously, and
rebuilds both position indexes. Purge is intentionally an explicit operation
because its cost is proportional to the database size.

## Key Decisions and Tradeoffs

- A directory format allows multiple coordinated files and independent
  metadata/index representations while remaining easy to copy as one unit.
- The `.cbdb` suffix improves recognition in file managers without coupling
  compatibility to a filename convention.
- Flat binary game records reduce overhead and support fast sequential import,
  at the cost of whole-file rewrites for variable-length edits.
- SQLite handles flexible metadata queries and migrations, while binary files
  handle the performance-sensitive game and position paths.
- Append-only position segments make imports fast and crash recovery simpler,
  but require periodic or demand-driven rebuilding.
- Soft deletion makes ordinary deletes cheap, while explicit purge controls
  when compaction and id remapping costs are paid.

## Potential Improvements

Future versions could add per-file checksums and recovery metadata, independent
component version numbers, stronger corruption diagnostics, compressed or
memory-mappable posting data, incremental index garbage collection, and a
transaction journal spanning SQLite and binary files. The version-`2`-to-`3`
mask migration is the first step toward broader compatibility migrations;
older versions are still rejected rather than migrated.
