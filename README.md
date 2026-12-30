# Chess Browser

**A fast desktop app for keeping, searching and studying large chess game collections.**

Chess Browser opens your PGN files and ChessBase databases as they are, and gives you a native
database format, `.cbdb`, built for collections of millions of games: it is compact, searches
positions instantly, and survives crashes without losing data. A command-line tool works on
the same databases for scripting and maintenance.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="doc/screenshots/database-dark.png">
  <img alt="The main window: a file explorer with favorites on the left, and a database of 2,072 Chess Olympiad games sorted by rating on the right" src="doc/screenshots/database.png">
</picture>

## Highlights

- **Browse like a file manager.** A built-in explorer with favorites and pinned folders. Click a
  database or PGN file and its games open in a sortable, filterable list, even with millions of rows.
- **Search by position.** In a `.cbdb` database, find every game that reached a position, or
  every game where a pattern of pieces appeared anywhere on the board.
- **Opening explorer.** See which moves were played from any position, how often, and how they
  scored, drawn from your own reference database.
- **Study and annotate.** Comments, variations, move symbols (`!`, `?!`, `??`…), board arrows and
  clock times, all saved back to the database.
- **Engine analysis.** Live analysis with Stockfish or any UCI engine, plus one-click analysis of
  whole game lists that marks mistakes, adds best lines and spots opening novelties.
- **Keep databases up to date.** Trackers follow Lichess or Chess.com players, or a Lichess
  broadcast, and add new games to your databases automatically.
- **Your files, your formats.** Works with PGN, classic ChessBase (`.cbh`, read-only) and its
  own `.cbdb` format, and copies games from one to another.

## A tour of the app

### Study annotated games

Double-click a game to open it in its own window. The notation pane shows the full game with
comments and variations, and move symbols are coloured by quality. Side tabs switch to the
opening book, a training view that reveals the game one move at a time, and the list of other
games that reached the current position.

![The game viewer showing an annotated World Championship game, with comments and side variations next to the board](doc/screenshots/viewer-notation.png)

### Explore openings with the book and an engine

The **Book** tab answers "what do people play here?" for the current position: each move's
popularity, score, average rating and performance, straight from your reference database. Turn
on the engine at the bottom for a live evaluation, with its best move drawn on the board.

![The book tab for the starting position, listing e4, d4, Nf3 and c4 with game counts and win/draw/loss bars, and Stockfish analysing below](doc/screenshots/book.png)

### Search for positions and piece patterns

The filter dialog combines game details (players, ratings, event, opening, dates, result) with
board searches. Every game is named from its moves with an ECO code and opening, shown, sorted
and filtered like any other column. An **exact** search finds every game that passed through a position, transpositions
included. A **mask** search finds games where a set of pieces stood on given squares at the same
moment, whatever the rest of the board looked like: here, a knight on e5 against a knight on f6
in a d4/d5 pawn structure.

![The filter dialog's position tab with a white knight on e5, a black knight on f6 and pawns on d4 and d5 placed on the board](doc/screenshots/search-dialog.png)

### And more

- **Multiple windows.** Open several databases and games side by side.
- **Crosstables.** Right-click a game, or press `T`, to see the crosstable of its tournament: grids, rounds, knockout brackets and team standings.
  Works in every database format; the app recognizes round robins, Swisses, matches and more from
  the games themselves.
- **Clipboard pane.** Copy games from anywhere, collect them in the app's clipboard, then paste
  them into another database. PGN or FEN on the system clipboard can be pasted straight into a game.
- **Background tasks.** Imports, copies, analysis runs and maintenance run in the background with
  progress in the **Tasks** tab, so you can keep working.
- **Board editor** for setting up positions, and **save, copy and paste** for whole games.
- **Look and feel.** Light and dark themes (or follow the system), several board styles and piece
  sets, and an adjustable text and icon size.
- **Updates.** The app checks GitHub for a new release when it starts and offers to install it. You
  can turn this off in **Settings → General**.

## The `.cbdb` format

Chess Browser stores its own databases in `.cbdb`, a format designed for the app. A PGN file is
easy to share but slow to search and edit; `.cbdb` keeps everything you can put in a PGN and adds
what a database needs:

| Feature | What it gives you |
| --- | --- |
| 📁 **One folder per database** | A `.cbdb` is an ordinary folder. Back it up, move it or sync it like any other folder. |
| 🗜️ **Compact** | About 166 bytes per game on average, measured on a 9.8-million-game reference database: half the size of the previous version of the format, with no decompression needed to read a game. |
| 🔎 **Instant board search** | Two built-in indexes, one for exact positions and one for piece patterns, answer board searches and opening-book questions without replaying every game. |
| ✅ **Lossless** | Every game reads back exactly as imported. Non-standard PGN tags keep their original order, and comments, variations and annotations are all kept. |
| 🛟 **Crash-safe** | Every change is journaled. If the app or the computer stops in the middle of an import or an edit, the database repairs itself the next time it opens: the change is either finished or rolled back, never left half done. |
| 🧾 **Self-checking** | Each game record and index entry carries a checksum, so damaged data is detected and pinpointed instead of being read silently. `chess_browser_cli verify` checks a whole database. |
| ✏️ **Cheap edits, reversible deletes** | Editing a game rewrites only that game, and the search indexes catch up incrementally. Deleted games can be restored until you choose to purge the database. |
| 👥 **Safe to share between windows** | Any number of windows or processes can read a database at once while a single writer makes changes, so nothing gets overwritten. |
| 🧬 **Duplicate-aware imports** | Importing a file again, or PGNs that overlap, skips games you already have, and the database remembers which file each game came from. |
| 🔄 **Built to evolve** | Every file records its own version. Older databases are upgraded in place with one click in the app, or with `chess_browser_cli migrate`. |

The full specification, with the file layout and the reasoning behind each choice, is in
[`chess_browser_core/CBDB_FORMAT.md`](chess_browser_core/CBDB_FORMAT.md).

### Other formats

- **PGN** files open directly: browse, filter and edit them without importing first. Import
  them into a `.cbdb` database to get board search and the opening book.
- **ChessBase** databases from ChessBase 6 to 16 (`.cbh`) open read-only, and their games can be
  copied into a `.cbdb` database. Details are in
  [`chess_browser_core/CBH_FORMAT.md`](chess_browser_core/CBH_FORMAT.md).

## Command-line tool

`chess_browser_cli` works on the same `.cbdb` databases as the app. It is useful for scripting,
for large imports on a server, and for maintenance.

```sh
chess_browser_cli import games.cbdb twic.pgn        # create or extend a database from a PGN file
chess_browser_cli book games.cbdb "<FEN>"           # opening statistics for a position
chess_browser_cli opening 1. e4 c5 2. Nf3 d6        # ECO code and name of some moves or a FEN
chess_browser_cli query-mask games.cbdb wNe5 bNf6   # games where these pieces stood together
chess_browser_cli status games.cbdb                 # size, health and index state
chess_browser_cli verify --deep games.cbdb          # check every checksum
chess_browser_cli tracker create ...                # follow a Lichess or Chess.com player
```

For example, the opening book for the starting position of the Olympiad database above:

```text
$ chess_browser_cli book olympiad2026.cbdb "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" --limit 4
Position: rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
Games in this position: 2072 (W/D/L 865/501/706, unknown 0, avg rating 2235, perf 2264)

Move        Games      %         W/D/L    Avg   Perf
e4            996    48%   422/237/337   2231   2260
d4            661    32%   260/158/243   2221   2228
Nf3           226    11%     101/59/66   2272   2329
c4            163     8%      73/44/46   2292   2349
```

Run `chess_browser_cli --help`, or `--help` after any command, for the full list: `list`, `show`
(which also names the game's opening), `query-position`, `reindex`, `compact`, `vacuum`, `purge`,
`migrate` and the `tracker` subcommands.

## Building from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) with
[pnpm](https://pnpm.io), and the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
for your platform (on Linux, WebKitGTK).

```sh
pnpm install                                # frontend dependencies
pnpm -C chess_browser_gui tauri dev         # run the desktop app in development mode
pnpm -C chess_browser_gui tauri build       # build an installable app bundle

cargo build --release -p chess_browser_cli  # build the command-line tool
```

For engine analysis, install [Stockfish](https://stockfishchess.org) (the app finds it
automatically) or add any UCI engine under **Settings → Engines**.

## Project layout

| Path | What it is |
| --- | --- |
| [`chess_browser_core`](chess_browser_core) | The Rust library: the `.cbdb` format, PGN and ChessBase readers, search, engines and trackers |
| [`chess_browser_gui`](chess_browser_gui) | The desktop app: a SolidJS frontend with a Tauri backend in `src-tauri` |
| [`chess_browser_cli`](chess_browser_cli) | The command-line tool |
| [`solid-chessboard`](solid-chessboard) | The chessboard component used by the app |

Contributors: [`AGENTS.md`](AGENTS.md) lists the build, test and lint commands that must stay
clean, and the frontend design rules. [`doc/releasing.md`](doc/releasing.md) explains how to
publish a release.
