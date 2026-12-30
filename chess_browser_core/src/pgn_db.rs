use std::path::{Path, PathBuf};

use crate::annotation::AnnotatedGame;
use crate::types::{GameResult, GameTags};
use crate::{ChessBrowserError, GameViewData, Result, build_game_view, game_view};

/// Ordinal identity of a game inside one PGN file. It is not a CBDB record ID
/// and becomes unstable when earlier games are removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PgnGameIndex(pub u32);

impl std::fmt::Display for PgnGameIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u32> for PgnGameIndex {
    fn from(v: u32) -> Self {
        Self(v)
    }
}

impl From<PgnGameIndex> for u32 {
    fn from(v: PgnGameIndex) -> Self {
        v.0
    }
}

impl crate::types::GameId for PgnGameIndex {}

#[derive(Debug, Clone)]
pub struct PgnListedGame {
    pub id: PgnGameIndex,
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<crate::types::GameDate>,
    pub round: Option<String>,
    pub result: Option<GameResult>,
    pub moves: u32,
    pub opening: Option<crate::openings::OpeningKey>,
}

/// One server-side page over the game catalog.
#[derive(Debug, Clone)]
pub struct PgnGamePage {
    /// Total matching games; `0` when the query ran with `include_total =
    /// false` (mirrors the CBDB listing, where only the first page pays for
    /// the count).
    pub total: u32,
    pub games: Vec<PgnListedGame>,
}

#[derive(Debug, Clone)]
pub struct PgnGameInfo {
    pub id: PgnGameIndex,
    pub initial_fen: String,
    pub moves: Vec<String>,
    pub tags: GameTags,
}

/// A game parsed from a PGN file, addressed by its 0-based ordinal index.
#[derive(Debug, Clone)]
pub struct PgnGame {
    /// Byte offset of the game's first tag in the file.
    pub start: usize,
    /// Byte offset immediately before the next PGN section.
    pub end: usize,
    pub tags: GameTags,
    pub outcome: Option<GameResult>,
    pub moves: u32,
    /// The game's opening, classified when the file is read.
    pub opening: Option<crate::openings::OpeningKey>,
}

/// The fully editable payload of one game, as passed to [`PgnDatabase::save_game`].
///
/// The standard tag roster is taken from [`tags`](Self::tags); `raw_tags` only
/// supplies custom (non-standard) tags, and any `FEN` entry in it is ignored
/// because a game's starting position is immutable through
/// [`PgnDatabase::save_game`] — it always comes from the position the game was
/// opened with. [`PgnDatabase::save_game_with_initial_fen`] is the one
/// explicit override. [`PgnDatabase::get_game_edit`] assembles
/// this from a stored game so callers can modify and save in place.
#[derive(Debug, Clone)]
pub struct GameEdit {
    /// Custom (non-standard) tags to write; `FEN` and standard tag names are
    /// skipped by the serializer.
    pub raw_tags: Vec<(String, String)>,
    /// Standard tags (event, site, date, round, white, black, result).
    pub tags: GameTags,
    /// Mainline, variations, NAGs and comments.
    pub annotations: AnnotatedGame,
}

/// Coarse classification of a raw PGN text snippet, as computed by
/// [`PgnDatabase::classify_text`] and [`PgnDatabase::text_status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgnTextStatus {
    /// Whitespace-only text.
    Empty,
    /// Non-empty text that parses cleanly but contains no games.
    NoGames,
    /// At least one game and no parse errors.
    Ok,
    /// At least one `[`-section failed to parse.
    ParseError,
}

impl PgnTextStatus {
    /// Stable wire label used by the GUI (`"empty"`, `"no_games"`, `"ok"`,
    /// `"parse_error"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::NoGames => "no_games",
            Self::Ok => "ok",
            Self::ParseError => "parse_error",
        }
    }
}

/// Backing storage for a PGN file's bytes.
///
/// Files at or below [`FileBytes::OWNED_MAX_BYTES`] are held as an owned copy:
/// cheap at that scale, immune to concurrent truncation, and free of any
/// interaction with the atomic rename used for writes. Larger files are
/// exposed through a read-only `mmap` so the kernel can evict pages under
/// memory pressure instead of pinning the whole file in the process heap.
/// Writes never mutate the map in place: every change rewrites the file
/// atomically via temp file + rename and then reloads from the new inode.
enum FileBytes {
    Owned(Vec<u8>),
    Mapped(memmap2::Mmap),
}

impl FileBytes {
    /// Largest file size kept as an owned copy. Covers virtually all real PGN
    /// collections; above it, mapping avoids holding the file in RSS.
    const OWNED_MAX_BYTES: u64 = 16 * 1024 * 1024;

    fn open(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::File::open(path)?;
        if file.metadata()?.len() <= Self::OWNED_MAX_BYTES {
            return Ok(Self::Owned(std::fs::read(path)?));
        }
        // SAFETY: the mapping is read-only and this process never mutates the
        // file in place — every write goes through temp file + rename and the
        // database reloads from the replacement inode afterwards. An external
        // truncation of the mapped file would fault on access (inherent to
        // `mmap`); callers mitigate this by re-statting before each use.
        match unsafe { memmap2::Mmap::map(&file) } {
            Ok(map) => Ok(Self::Mapped(map)),
            Err(_) => Ok(Self::Owned(std::fs::read(path)?)),
        }
    }
}

impl std::ops::Deref for FileBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            Self::Mapped(map) => map,
        }
    }
}

/// An in-memory, PGN-backed game collection.
///
/// Opening builds a lightweight metadata catalog. Full move trees are parsed
/// only when a game is viewed or edited. Game identity is the 0-based ordinal
/// index in the file. Saving an edited game re-serializes just that game and
/// rewrites the file atomically, leaving every other game's bytes untouched.
pub struct PgnDatabase {
    path: PathBuf,
    file_bytes: FileBytes,
    /// Start offsets of every `[`-tag section; used by the tests to verify the
    /// `starts.len() == games + errors` invariant.
    #[allow(dead_code)]
    starts: Vec<usize>,
    games: Vec<PgnGame>,
    errors: Vec<(usize, String)>,
}

impl PgnDatabase {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file_bytes = FileBytes::open(&path)?;
        Self::from_source(path, file_bytes)
    }

    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let metadata = std::fs::metadata(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ChessBrowserError::PgnFileNotFound(path.display().to_string())
            } else {
                ChessBrowserError::Other(format!(
                    "Could not access PGN file {}: {}",
                    path.display(),
                    e
                ))
            }
        })?;
        if !metadata.is_file() {
            return Err(ChessBrowserError::Other(format!(
                "PGN path is not a file: {}",
                path.display()
            )));
        }
        Self::open(path).map_err(|error| match error {
            ChessBrowserError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
                ChessBrowserError::PgnFileNotFound(path.display().to_string())
            }
            error => error,
        })
    }

    /// Builds a read-only catalog straight from PGN text, with no backing
    /// file. Game ordinals, listings and parse errors behave exactly like a
    /// database opened over a file holding the same bytes, so clipboard and
    /// preview flows can inspect text without materializing a snapshot file.
    /// Mutating operations ([`Self::save_game`], [`Self::create_game`],
    /// [`Self::append_pgn_text`], [`Self::delete_game`]) are rejected because
    /// there is no file to write back to; use [`Self::open`] when edits must
    /// persist.
    pub fn from_text(text: &str) -> Result<Self> {
        Self::from_source(
            PathBuf::new(),
            FileBytes::Owned(text.as_bytes().to_vec()),
        )
    }

    /// Classifies raw PGN text for status display. The heuristic mirrors the
    /// historical GUI logic exactly: whitespace-only text is
    /// [`PgnTextStatus::Empty`]; anything else goes through the same summary
    /// parse used by [`PgnDatabase::open`] — no games and no errors is
    /// [`PgnTextStatus::NoGames`], any errored section is
    /// [`PgnTextStatus::ParseError`], otherwise [`PgnTextStatus::Ok`]. A fatal
    /// parse failure surfaces as `Err`, exactly like opening a database over
    /// the same bytes would.
    pub fn classify_text(text: &str) -> Result<PgnTextStatus> {
        Ok(Self::from_text(text)?.text_status(text))
    }

    /// Status of this database's source text without re-parsing it: combines
    /// the emptiness check on `source_text` with this catalog's game/error
    /// state (the same data [`Self::list_games`] and [`Self::errors`] expose).
    /// Prefer this over [`Self::classify_text`] when the database is already
    /// open.
    pub fn text_status(&self, source_text: &str) -> PgnTextStatus {
        if source_text.trim().is_empty() {
            PgnTextStatus::Empty
        } else if self.games.is_empty() && self.errors.is_empty() {
            PgnTextStatus::NoGames
        } else if self.errors.is_empty() {
            PgnTextStatus::Ok
        } else {
            PgnTextStatus::ParseError
        }
    }

    /// Refuses mutations on a catalog built by [`Self::from_text`], which has
    /// no backing file to splice into.
    fn ensure_file_backed(&self) -> Result<()> {
        if self.path.as_os_str().is_empty() {
            return Err(ChessBrowserError::Other(
                "This PGN collection has no backing file; open it from disk to modify it".into(),
            ));
        }
        Ok(())
    }

    fn from_source(path: PathBuf, file_bytes: FileBytes) -> Result<Self> {
        // P2: single-pass fused starts + summaries (one O(n) mem scan vs two).
        let (starts, (collected, errors)) =
            crate::pgn::collect_summaries_and_starts(&file_bytes)?;

        // The parser consumes one `[`-section per outcome, so the error
        // `game_number` values (1-based section ordinals) tell us which
        // sections produced no game.
        let errored: std::collections::HashSet<usize> = errors.iter().map(|(n, _)| *n).collect();
        let mut collected = collected.into_iter();
        let mut games = Vec::new();
        for (i, &start) in starts.iter().enumerate() {
            if errored.contains(&(i + 1)) {
                continue;
            }
            let Some(g) = collected.next() else {
                break;
            };
            games.push(PgnGame {
                start,
                end: starts.get(i + 1).copied().unwrap_or(file_bytes.len()),
                tags: g.tags,
                outcome: g.outcome,
                moves: g.moves,
                opening: g.opening,
            });
        }

        Ok(Self {
            path,
            file_bytes,
            starts,
            games,
            errors,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// File hash of the underlying bytes (xxh3 of `file_bytes`). Used to avoid
    /// a second `File::open` + streaming hash when the database is already
    /// materialized (e.g. per-job `PgnSourceCache`).
    pub fn file_hash(&self) -> u64 {
        crate::pgn::hash_bytes(&self.file_bytes)
    }

    fn game_bytes(&self, index: u32) -> Result<&[u8]> {
        let game = self
            .games
            .get(index as usize)
            .ok_or_else(|| game_not_found(index))?;
        Ok(&self.file_bytes[game.start..game.end])
    }

    fn load_game(&self, index: u32) -> Result<crate::pgn::GameWithMoves> {
        let bytes = self.game_bytes(index)?;
        let (games, errors) = crate::pgn::collect_games_bytes(bytes)?;
        if let Some((_, error)) = errors.first() {
            return Err(ChessBrowserError::Other(error.clone()));
        }
        games
            .into_iter()
            .next()
            .ok_or_else(|| game_not_found(index))
    }

    /// Parse errors reported while reading the file, as `(1-based game-section
    /// ordinal, message)` pairs. The ordinal counts every `[`-tag section in
    /// the file, so it can skip numbers when sections failed to parse. Errored
    /// games are not part of the listing.
    pub fn errors(&self) -> &[(usize, String)] {
        &self.errors
    }

    pub fn game_count(&self) -> u32 {
        self.games.len() as u32
    }

    /// A game's standard tags and move count from the catalog, without
    /// parsing its moves.
    pub(crate) fn tags_and_moves(&self, index: u32) -> Option<(&GameTags, u32)> {
        self.games.get(index as usize).map(|game| (&game.tags, game.moves))
    }

    pub fn list_games(&self) -> Vec<PgnListedGame> {
        self.games
            .iter()
            .enumerate()
            .map(|(i, g)| listed_game(PgnGameIndex(i as u32), g))
            .collect()
    }

    /// One sorted, paged slice of the catalog, restricted to games matching
    /// `query`. Sort semantics mirror the CBDB listing
    /// (`metadata_db::qualified_sort_expression`): unknown columns fall back
    /// to date, text compares case-insensitively, and a missing value orders
    /// like SQL `NULL` (first ascending, last descending). Ties break by
    /// ascending ordinal so pagination is stable. Filter semantics mirror
    /// `metadata_db::build_where_clause` via [`crate::pgn_filter::PgnFilter`].
    pub fn page_games(
        &self,
        query: &crate::types::MetadataQuery,
        params: &crate::types::ListParams<'_>,
    ) -> PgnGamePage {
        use crate::types::ListParams;
        let ListParams {
            sort,
            descending,
            offset,
            limit,
            include_total,
        } = *params;

        let filter = crate::pgn_filter::PgnFilter::from_query(query);
        let mut matched = 0u32;
        let mut keyed: Vec<(SortKey, u32)> = Vec::new();
        for (i, game) in self.games.iter().enumerate() {
            if !filter.matches(&game.tags, game.moves, game.opening) {
                continue;
            }
            matched += 1;
            keyed.push((sort_key(sort, i as u32, game), i as u32));
        }
        keyed.sort_unstable_by(|(ka, ia), (kb, ib)| {
            let ordering = ka.cmp(kb);
            let ordering = if descending {
                ordering.reverse()
            } else {
                ordering
            };
            ordering.then_with(|| ia.cmp(ib))
        });

        let start = (offset as usize).min(keyed.len());
        let end = start.saturating_add(limit as usize).min(keyed.len());
        let games = keyed[start..end]
            .iter()
            .map(|&(_, i)| listed_game(PgnGameIndex(i), &self.games[i as usize]))
            .collect();

        PgnGamePage {
            total: if include_total { matched } else { 0 },
            games,
        }
    }

    /// Resolves a [`GameSelector`] against this file's catalog, returning
    /// game ordinals. Position filters have no PGN counterpart and are
    /// rejected.
    pub fn resolve_selection(&self, selector: &crate::database::GameSelector) -> Result<Vec<u32>> {
        let (filter, exclude_ids) = match selector {
            crate::database::GameSelector::Ids { ids } => return Ok(ids.clone()),
            crate::database::GameSelector::AllMatching { filter, exclude_ids } => {
                (filter, exclude_ids)
            }
        };        let metadata = match filter {
            Some(f) => {
                if f.board.is_some() {
                    return Err(ChessBrowserError::Other(
                        "Position filters are not supported for PGN files".into(),
                    ));
                }
                f.metadata.clone()
            }
            None => crate::types::MetadataQuery::default(),
        };
        let page = self.page_games(
            &metadata,
            &crate::types::ListParams {
                sort: "id",
                descending: false,
                offset: 0,
                limit: u32::MAX,
                include_total: false,
            },
        );
        let ids: Vec<u32> = page.games.into_iter().map(|g| g.id.0).collect();
        if exclude_ids.is_empty() {
            Ok(ids)
        } else {
            use std::collections::HashSet;
            let excluded: HashSet<u32> = exclude_ids.iter().copied().collect();
            Ok(ids.into_iter().filter(|id| !excluded.contains(id)).collect())
        }
    }

    /// Distinct player names with game counts, mirroring the CBDB
    /// aggregation (`metadata_db::list_players`): a name is counted once per
    /// game even when it appears on both sides, empty names are skipped, and
    /// ordering is case-insensitive by name.
    pub fn list_players(&self) -> Vec<crate::types::PlayerEntry> {
        use std::collections::HashMap;
        let mut counts: HashMap<String, u32> = HashMap::new();
        for game in &self.games {
            for side in [&game.tags.white, &game.tags.black] {
                let Some(name) = side else { continue };
                if name.is_empty() {
                    continue;
                }
                *counts.entry(name.clone()).or_insert(0) += 1;
            }
        }
        let mut entries: Vec<_> = counts
            .into_iter()
            .map(|(name, games)| crate::types::PlayerEntry { name, games })
            .collect();
        entries.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        entries
    }

    /// Distinct event names with game counts and year ranges, mirroring the
    /// CBDB aggregation (`metadata_db::list_events`). Empty event names are
    /// skipped; the year range spans games whose date carries a year.
    pub fn list_events(&self) -> Vec<crate::types::EventEntry> {
        use std::collections::HashMap;
        struct Agg {
            games: u32,
            year_from: Option<u16>,
            year_to: Option<u16>,
        }
        let mut aggs: HashMap<String, Agg> = HashMap::new();
        for game in &self.games {
            let Some(name) = &game.tags.event else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let year = game.tags.date.and_then(|d| d.year);
            let agg = aggs.entry(name.clone()).or_insert(Agg {
                games: 0,
                year_from: None,
                year_to: None,
            });
            agg.games += 1;
            if let Some(year) = year {
                agg.year_from = Some(agg.year_from.map_or(year, |y: u16| y.min(year)));
                agg.year_to = Some(agg.year_to.map_or(year, |y: u16| y.max(year)));
            }
        }
        let mut entries: Vec<_> = aggs
            .into_iter()
            .map(|(name, agg)| crate::types::EventEntry {
                name,
                games: agg.games,
                year_from: agg.year_from,
                year_to: agg.year_to,
            })
            .collect();
        entries.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        entries
    }

    pub fn get_game(&self, index: u32) -> Option<PgnGameInfo> {
        let g = self.load_game(index).ok()?;
        Some(PgnGameInfo {
            id: PgnGameIndex(index),
            initial_fen: g.initial_fen,
            moves: g.moves.into_iter().map(|m| m.uci).collect(),
            tags: g.tags.clone(),
        })
    }

    pub fn load_game_view(&self, index: u32) -> Result<GameViewData> {
        let g = self.load_game(index)?;
        let mut view = build_game_view(
            index,
            g.initial_fen,
            &g.moves.iter().map(|m| m.uci.clone()).collect::<Vec<_>>(),
            g.annotations.as_ref(),
            &g.tags,
            Some(&g.clock_tag),
        )?;
        view.tags.custom_tags = crate::types::split_custom_tags(&g.raw_tags);
        Ok(view)
    }

    /// The full editable payload of a stored game: custom tags, standard
    /// tags, and its annotations (or a plain mainline derived from the stored
    /// moves when the game had no NAGs/comments/variations).
    pub fn get_game_edit(&self, index: u32) -> Option<GameEdit> {
        let g = self.load_game(index).ok()?;
        let annotations = match g.annotations.clone() {
            Some(a) => a,
            None => {
                let ucis: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
                crate::annotation::annotated_from_ucis(&g.initial_fen, &ucis).ok()?
            }
        };
        Some(GameEdit {
            raw_tags: g.raw_tags.clone(),
            tags: g.tags.clone(),
            annotations,
        })
    }

    /// Persists a fully edited game: custom tags, standard tags and the
    /// annotation tree (mainline, variations, NAGs, comments).
    ///
    /// The edited mainline is replayed from the game's initial position to
    /// validate legality, then the game is re-serialized and spliced into the
    /// file. Every other game's original bytes are preserved verbatim, and the
    /// whole file is rewritten atomically (temp file + rename). Afterwards the
    /// database is re-parsed from the rewritten file.
    ///
    /// A game's starting position is immutable through [`Self::save_game`]:
    /// the `FEN` value written (if any) always comes from the stored position,
    /// never from `edit.raw_tags`. [`Self::save_game_with_initial_fen`] is the
    /// one explicit override.
    ///
    /// If the file changed on disk since this database was opened (e.g. edited
    /// by another process), saving is refused and nothing is written.
    pub fn save_game(&mut self, index: u32, edit: &GameEdit) -> Result<()> {
        self.save_game_with_initial_fen(index, edit, "")
    }

    /// Like [`Self::save_game`], but a non-empty `initial_fen` replaces the
    /// game's starting position (the GUI's "set up position" feature): the
    /// edited mainline is replayed from it, the written `FEN` tag comes from
    /// it, and the re-parse check compares against it. Empty or
    /// whitespace-only values keep the stored position.
    pub fn save_game_with_initial_fen(
        &mut self,
        index: u32,
        edit: &GameEdit,
        initial_fen: &str,
    ) -> Result<()> {
        self.ensure_file_backed()?;
        let annotations = edit.annotations.normalized();
        let game = self.load_game(index)?;

        // An explicit, non-empty FEN replaces the stored starting position;
        // `edit.raw_tags` `FEN` entries never do.
        let effective_fen = {
            let trimmed = initial_fen.trim();
            if trimmed.is_empty() {
                &game.initial_fen
            } else {
                trimmed
            }
        };

        let mut board = crate::board::BoardState::new(Some(effective_fen))?;
        for mv in &annotations.moves {
            game_view::validate_annotated_move(&mut board, mv, 0)?;
        }

        let new_text = crate::pgn_writer::serialize_game_with_initial_tags(
            &edit.raw_tags,
            &edit.tags,
            game.outcome,
            effective_fen,
            annotations.initial_comment.as_deref(),
            &annotations.initial_tags,
            &annotations.moves,
        )?;

        // The serialized game must re-parse to exactly the intended game:
        // same starting position, same mainline, and no errors. This catches
        // writer bugs and stored SANs that re-parse to a different legal move.
        let (reparsed, re_errors) = crate::pgn::collect_games_bytes(new_text.as_bytes())?;
        let intended_ucis: Vec<String> = annotations
            .moves
            .iter()
            .filter(|m| !m.uci.is_empty())
            .map(|m| m.uci.clone())
            .collect();
        let re_ok = match reparsed.first() {
            Some(g) if reparsed.len() == 1 => {
                let ucis: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
                ucis == intended_ucis && g.initial_fen == effective_fen
            }
            _ => false,
        };
        if !re_errors.is_empty() || !re_ok {
            return Err(ChessBrowserError::Other(format!(
                "Refusing to save: the edited game does not re-parse cleanly ({})",
                re_errors
                    .first()
                    .map(|(_, e)| e.as_str())
                    .unwrap_or("no game produced")
            )));
        }

        // Refuse to write if the file changed on disk since we opened it:
        // the splice offsets below come from our snapshot, so writing over a
        // newer file would silently discard another process's changes. The
        // whole-bytes comparison (not just game starts) also catches edits
        // that keep the start offsets identical, e.g. comment changes.
        let current = std::fs::read(&self.path)?;
        if current != *self.file_bytes {
            return Err(ChessBrowserError::Other(
                "Refusing to save: the file changed on disk since it was opened; reopen and retry"
                    .into(),
            ));
        }

        let start = self
            .games
            .get(index as usize)
            .ok_or_else(|| game_not_found(index))?
            .start;
        let end = self
            .games
            .get(index as usize + 1)
            .map(|g| g.start)
            .unwrap_or(self.file_bytes.len());

        self.splice_and_reload(start, end, new_text.as_bytes())
    }

    /// Persists a brand-new game the user typed into the viewer (moves, tags,
    /// annotations) at the given initial position.
    ///
    /// Unlike an import, no dedup check is performed: the user explicitly
    /// asked for this game, so it is appended to the end of the file even if
    /// an identical game already exists. The mainline is derived from the
    /// annotation moves, validated by replaying from `initial_fen`, then the
    /// game is serialized to PGN text. Like [`Self::save_game`] the write is
    /// atomic and refused if the file changed on disk since it was opened,
    /// after which the database is re-parsed from the new file.
    ///
    /// `raw_tags` carries the viewer's custom (non-standard) headers — e.g.
    /// an auto-added `Variant "Chess960"` — exactly like
    /// [`GameEdit::raw_tags`]; `FEN`, `SetUp` and standard names in it are
    /// skipped by the serializer.
    ///
    /// Returns the new game's index (the number of games before this one).
    pub fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        raw_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<u32> {
        self.ensure_file_backed()?;
        self.append_validated_game(initial_fen, tags, None, raw_tags, annotations)
    }

    /// Appends a validated game to the end of the PGN file.
    ///
    /// Shared by [`Self::create_game`] and pasting parsed PGN text via
    /// [`Self::append_pgn_text`] (custom tags preserved). The mainline is
    /// replayed from `initial_fen` to validate legality, the game is
    /// serialized to PGN text, must re-parse back to exactly the intended
    /// game, then is spliced in atomically. The write is refused if the file
    /// changed on disk since this database was opened.
    fn append_validated_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        outcome: Option<GameResult>,
        raw_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<u32> {
        let annotations = annotations.normalized();

        let mut board = crate::board::BoardState::new(Some(initial_fen))?;
        for mv in &annotations.moves {
            game_view::validate_annotated_move(&mut board, mv, 0)?;
        }

        let new_text = crate::pgn_writer::serialize_game_with_initial_tags(
            raw_tags,
            tags,
            outcome,
            initial_fen,
            annotations.initial_comment.as_deref(),
            &annotations.initial_tags,
            &annotations.moves,
        )?;

        // The serialized game must re-parse to exactly the intended game:
        // same starting position, same mainline, and no errors. This catches
        // writer bugs and stored SANs that re-parse to a different legal move.
        let (reparsed, re_errors) = crate::pgn::collect_games_bytes(new_text.as_bytes())?;
        let intended_ucis: Vec<String> = annotations
            .moves
            .iter()
            .filter(|m| !m.uci.is_empty())
            .map(|m| m.uci.clone())
            .collect();
        let re_ok = match reparsed.first() {
            Some(g) if reparsed.len() == 1 => {
                let ucis: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
                ucis == intended_ucis && g.initial_fen == initial_fen
            }
            _ => false,
        };
        if !re_errors.is_empty() || !re_ok {
            return Err(ChessBrowserError::Other(format!(
                "Refusing to create: the new game does not re-parse cleanly ({})",
                re_errors
                    .first()
                    .map(|(_, e)| e.as_str())
                    .unwrap_or("no game produced")
            )));
        }

        let new_index = self.games.len() as u32;
        let start = self.file_bytes.len();

        // Separate the appended game from the previous one with a blank line
        // (the serialized game itself already ends with a newline).
        let mut new_bytes = new_text.into_bytes();
        if start != 0 {
            new_bytes.insert(0, b'\n');
        }

        self.splice_and_reload(start, start, &new_bytes)?;
        Ok(new_index)
    }

    /// Parses `text` as PGN and appends every game in it to the file, in
    /// order. Like [`Self::create_game`] no dedup is performed: every parsed
    /// game is appended even if an identical one already exists. Custom tags
    /// are preserved; games that fail to append (e.g. an illegal move) are
    /// reported as errors and skipped without aborting the rest.
    ///
    /// Returns the number of games appended and the `(1-based game number,
    /// message)` errors (parse errors plus per-game append failures).
    ///
    /// P4: Batched rewrite — validates all games first, then performs a single
    /// `splice_and_reload` (one `atomic_write` + one `open` + one `stat`) instead
    /// of `N` per-game rewrites. For `N=8000` this is 8000× RTT vs 1× on CIFS.
    pub fn append_pgn_text(&mut self, text: &str) -> Result<(u32, Vec<(usize, String)>)> {
        self.ensure_file_backed()?;
        let (games, mut errors) = crate::pgn::collect_games_bytes(text.as_bytes())?;
        // Validate and serialize all games before touching the file — keeps the
        // operation atomic: a validation failure for one game does not leave a
        // partially appended file.
        let mut serialized = Vec::new();
        for (i, g) in games.iter().enumerate() {
            let annotations = match g.annotations.clone() {
                Some(a) => a,
                None => {
                    let ucis: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
                    match crate::annotation::annotated_from_ucis(&g.initial_fen, &ucis) {
                        Ok(a) => a,
                        Err(e) => {
                            errors.push((i + 1, format!("Failed to replay moves: {e}")));
                            continue;
                        }
                    }
                }
            };
            // Reuse validation path from `append_validated_game` without the per-game splice.
            let normalized = annotations.normalized();
            let mut board = match crate::board::BoardState::new(Some(&g.initial_fen)) {
                Ok(b) => b,
                Err(e) => {
                    errors.push((i + 1, format!("Invalid FEN: {e}")));
                    continue;
                }
            };
            let mut validation_failed = false;
            for mv in &normalized.moves {
                if let Err(e) = crate::game_view::validate_annotated_move(&mut board, mv, 0) {
                    errors.push((i + 1, format!("Illegal move: {e}")));
                    validation_failed = true;
                    break;
                }
            }
            if validation_failed {
                continue;
            }
            let new_text = match crate::pgn_writer::serialize_game_with_initial_tags(
                &g.raw_tags,
                &g.tags,
                g.outcome,
                &g.initial_fen,
                normalized.initial_comment.as_deref(),
                &normalized.initial_tags,
                &normalized.moves,
            ) {
                Ok(t) => t,
                Err(e) => {
                    errors.push((i + 1, e.to_string()));
                    continue;
                }
            };
            // Re-parse check — catches writer bugs / SAN drift.
            let (reparsed, re_errors) = match crate::pgn::collect_games_bytes(new_text.as_bytes()) {
                Ok(v) => v,
                Err(e) => {
                    errors.push((i + 1, e.to_string()));
                    continue;
                }
            };
            let intended_ucis: Vec<String> = normalized
                .moves
                .iter()
                .filter(|m| !m.uci.is_empty())
                .map(|m| m.uci.clone())
                .collect();
            let re_ok = match reparsed.first() {
                Some(rg) if reparsed.len() == 1 => {
                    let ucis: Vec<String> = rg.moves.iter().map(|m| m.uci.clone()).collect();
                    ucis == intended_ucis && rg.initial_fen == g.initial_fen
                }
                _ => false,
            };
            if !re_errors.is_empty() || !re_ok {
                errors.push((
                    i + 1,
                    format!(
                        "Refusing to create: the new game does not re-parse cleanly ({})",
                        re_errors
                            .first()
                            .map(|(_, e)| e.as_str())
                            .unwrap_or("no game produced")
                    ),
                ));
                continue;
            }
            serialized.push(new_text);
        }
        if serialized.is_empty() {
            return Ok((0, errors));
        }
        // Single atomic splice for the whole batch.
        let start = self.file_bytes.len();
        let to_add = serialized.len() as u32;
        let mut new_bytes = Vec::new();
        for (idx, text) in serialized.into_iter().enumerate() {
            if idx == 0 {
                if start != 0 {
                    new_bytes.push(b'\n');
                }
            } else {
                new_bytes.extend_from_slice(b"\n\n");
            }
            new_bytes.extend_from_slice(text.as_bytes());
            // `serialize_game_with_initial_tags` already ends with newline.
        }
        self.splice_and_reload(start, start, &new_bytes)?;
        Ok((to_add, errors))
    }

    /// The exact file bytes of a game (first tag through the final result
    /// token), preserving all original formatting, ordering and custom tags.
    pub fn raw_game_text(&self, index: u32) -> Option<&str> {
        let game = self.games.get(index as usize)?;
        let end = self
            .games
            .get(index as usize + 1)
            .map(|g| g.start)
            .unwrap_or(self.file_bytes.len());
        std::str::from_utf8(&self.file_bytes[game.start..end]).ok()
    }

    pub fn raw_games_text(&self, indices: &[u32]) -> Vec<String> {
        indices
            .iter()
            .filter_map(|index| self.raw_game_text(*index))
            .map(|text| text.trim_end().to_string())
            .collect()
    }

    /// Physically removes a game from the PGN file; later games shift one
    /// index down. PGN files do not support soft delete, so the game's bytes
    /// are simply spliced out via [`Self::splice_and_reload`].
    pub fn delete_game(&mut self, index: u32) -> Result<()> {
        self.ensure_file_backed()?;
        let game = self
            .games
            .get(index as usize)
            .ok_or_else(|| game_not_found(index))?;
        let start = game.start;
        let end = self
            .games
            .get(index as usize + 1)
            .map(|g| g.start)
            .unwrap_or(self.file_bytes.len());
        self.splice_and_reload(start, end, &[])
    }

    /// Physically removes several games, handling shifting indexes centrally.
    pub fn delete_games(&mut self, indices: &[u32]) -> Result<u32> {
        let mut indices = indices.to_vec();
        indices.sort_unstable_by(|a, b| b.cmp(a));
        indices.dedup();
        for index in &indices {
            self.delete_game(*index)?;
        }
        Ok(indices.len() as u32)
    }

    /// Replaces the byte span `[start, end)` with `replacement` and reloads.
    ///
    /// Refuses to write if the file changed on disk since this database was
    /// opened (e.g. edited by another process): the splice offsets come from
    /// our snapshot, so writing over a newer file would silently discard
    /// another process's changes. The whole-bytes comparison (not just game
    /// starts) also catches edits that keep the start offsets identical, e.g.
    /// comment changes. The rewrite is atomic (temp file + rename), after
    /// which the database is re-parsed from the new file.
    fn splice_and_reload(&mut self, start: usize, end: usize, replacement: &[u8]) -> Result<()> {
        let current = std::fs::read(&self.path)?;
        if current != *self.file_bytes {
            return Err(ChessBrowserError::Other(
                "Refusing to write: the file changed on disk since it was opened; reopen and retry"
                    .into(),
            ));
        }

        let mut new_bytes = Vec::with_capacity(self.file_bytes.len() + replacement.len());
        new_bytes.extend_from_slice(&self.file_bytes[..start]);
        new_bytes.extend_from_slice(replacement);
        new_bytes.extend_from_slice(&self.file_bytes[end..]);

        crate::storage::atomic_write(&self.path, &new_bytes)?;
        *self = Self::open(&self.path)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Capability traits — strict `GameId` delegates.

impl crate::db_traits::sealed::Sealed for PgnDatabase {}

impl crate::db_traits::GameSource for PgnDatabase {
    type Id = PgnGameIndex;

    fn game_count(&self) -> crate::Result<u64> {
        Ok(u64::from(self.game_count()))
    }

    fn load_game_view(&self, id: Self::Id) -> crate::Result<crate::GameViewData> {
        self.load_game_view(id.0)
    }
}

impl crate::db_traits::PgnQueryable for PgnDatabase {
    type Id = PgnGameIndex;

    fn pgn_page_games(
        &self,
        query: &crate::types::MetadataQuery,
        params: crate::types::ListParams<'_>,
    ) -> crate::pgn_db::PgnGamePage {
        self.page_games(query, &params)
    }

    fn pgn_list_players(&self) -> Vec<crate::types::PlayerEntry> {
        self.list_players()
    }

    fn pgn_list_events(&self) -> Vec<crate::types::EventEntry> {
        self.list_events()
    }

    fn pgn_game_count(&self) -> u32 {
        self.game_count()
    }

    fn pgn_load_game_view(&self, id: Self::Id) -> crate::Result<crate::GameViewData> {
        self.load_game_view(id.0)
    }
}

impl crate::db_traits::MutableGameStore for PgnDatabase {
    const SUPPORTS_SOFT_DELETE: bool = false;

    fn save_game(
        &mut self,
        id: Self::Id,
        edit: &crate::pgn_db::GameEdit,
    ) -> crate::Result<()> {
        self.save_game(id.0, edit)
    }

    fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &crate::types::GameTags,
        annotations: &crate::AnnotatedGame,
    ) -> crate::Result<Self::Id> {
        Ok(PgnGameIndex(
            self.create_game(initial_fen, tags, &[], annotations)?,
        ))
    }

    fn delete_games(&mut self, ids: &[Self::Id]) -> crate::Result<u32> {
        let raw: Vec<u32> = ids.iter().map(|id| id.0).collect();
        self.delete_games(&raw)
    }
}

fn game_not_found(index: u32) -> ChessBrowserError {
    ChessBrowserError::Other(format!("Game {index} not found"))
}

/// Sort key for one catalog row. Ordering is always "ascending with missing
/// values first" (SQLite treats `NULL` as smallest); descending queries
/// reverse the whole comparison in [`PgnDatabase::page_games`], which also
/// moves missing values last — exactly like SQL `ORDER BY ... DESC`.
enum SortKey {
    Id(u32),
    Text(Option<String>),
    Num(Option<u32>),
    Date(crate::types::GameDate),
}

impl Ord for SortKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, other) {
            (Self::Id(a), Self::Id(b)) => a.cmp(b),
            // Same column ⇒ same variant on both sides; a mismatch can only
            // come from a bug, so any deterministic order is fine.
            _ => match (self, other) {
                (Self::Text(a), Self::Text(b)) => a.cmp(b),
                (Self::Num(a), Self::Num(b)) => a.cmp(b),
                (Self::Date(a), Self::Date(b)) => a.cmp(b),
                _ => Ordering::Equal,
            },
        }
    }
}

impl PartialOrd for SortKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Eq for SortKey {}

impl PartialEq for SortKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

fn sort_key(sort: &str, index: u32, game: &PgnGame) -> SortKey {
    let tags = &game.tags;
    match sort {
        "id" => SortKey::Id(index),
        "white" => SortKey::Text(tags.white.as_deref().map(str::to_ascii_lowercase)),
        "black" => SortKey::Text(tags.black.as_deref().map(str::to_ascii_lowercase)),
        "event" => SortKey::Text(tags.event.as_deref().map(str::to_ascii_lowercase)),
        "site" => SortKey::Text(tags.site.as_deref().map(str::to_ascii_lowercase)),
        "round" => SortKey::Text(tags.round.as_deref().map(str::to_ascii_lowercase)),
        "white_elo" => SortKey::Num(tags.white_elo.map(u32::from)),
        "black_elo" => SortKey::Num(tags.black_elo.map(u32::from)),
        "moves" => SortKey::Num(Some(game.moves)),
        "result" => SortKey::Text(tags.result.map(|r| r.as_pgn_str().to_string())),
        // By ECO code, then name within a code, like the CBDB listing.
        "eco" | "opening" => SortKey::Num(game.opening.map(crate::openings::OpeningKey::get)),
        // Unknown columns fall back to the date ordering, matching the CBDB
        // listing. A missing date sorts like an all-NULL tuple.
        _ => SortKey::Date(tags.date.unwrap_or(crate::types::GameDate {
            year: None,
            month: None,
            day: None,
        })),
    }
}

fn listed_game(id: PgnGameIndex, g: &PgnGame) -> PgnListedGame {
    PgnListedGame {
        id,
        white: g.tags.white.clone(),
        black: g.tags.black.clone(),
        white_elo: g.tags.white_elo,
        black_elo: g.tags.black_elo,
        event: g.tags.event.clone(),
        site: g.tags.site.clone(),
        date: g.tags.date,
        round: g.tags.round.clone(),
        result: g.tags.result,
        moves: g.moves,
        opening: g.opening,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::AnnotatedMove;
    use crate::types::GameDate;
    use crate::{GameResult, annotated_game_from_tree};
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    const THREE_GAMES: &str = r#"[Event "Ruy Lopez"]
[Site "Test"]
[Date "2026.01.01"]
[Round "1"]
[White "Player A"]
[Black "Player B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "Queen's Gambit"]
[Site "Test"]
[Date "2026.01.01"]
[Round "2"]
[White "Player C"]
[Black "Player D"]
[Result "*"]

1. d4 d5 2. c4 e6 *

[Event "Scholar's Mate"]
[Site "Test"]
[Date "2026.01.02"]
[Round "3"]
[White "Player E"]
[Black "Player F"]
[Result "1-0"]

1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0
"#;

    fn write_pgn(content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_pgn_db_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("db_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path
    }

    fn mv(san: &str, uci: &str) -> AnnotatedMove {
        AnnotatedMove {
            san: san.into(),
            uci: uci.into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        }
    }

    #[test]
    fn test_open_lists_games() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty());
        assert_eq!(db.game_count(), 3);

        let listed = db.list_games();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].white.as_deref(), Some("Player A"));
        assert_eq!(listed[0].result, Some(GameResult::WhiteWins));
        assert_eq!(listed[0].moves, 4);
        assert_eq!(listed[1].result, Some(GameResult::Unknown));
        assert_eq!(listed[2].black.as_deref(), Some("Player F"));
        assert_eq!(
            listed[2].date,
            Some(GameDate {
                year: Some(2026),
                month: Some(1),
                day: Some(2)
            })
        );
    }

    #[test]
    fn test_open_lists_tagless_game() {
        let path = write_pgn("\n1. e4 e5 2. Nf3 *\n");
        let db = PgnDatabase::open(&path).unwrap();

        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 1);
        assert_eq!(db.get_game(0).unwrap().moves.len(), 3);
    }

    /// A tagless game between tagged games must get its own section (blank
    /// line separated), be loadable, and keep section/parse pairing aligned.
    #[test]
    fn test_open_mixed_tagged_and_tagless_games() {
        let path = write_pgn(
            "[Event \"First\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n\n1. d4 d5 *\n\n[Event \"Third\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n\n1. c4 c5 *\n",
        );
        let db = PgnDatabase::open(&path).unwrap();

        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 3);
        assert_eq!(db.starts.len(), db.game_count() as usize);

        let tagless = db.get_game(1).unwrap();
        assert_eq!(tagless.moves, vec!["d2d4", "d7d5"]);
        assert_eq!(tagless.tags.white, None);
        assert_eq!(db.get_game(0).unwrap().tags.event.as_deref(), Some("First"));
        assert_eq!(db.get_game(2).unwrap().tags.event.as_deref(), Some("Third"));
    }

    /// Deleting a tagged game must not swallow the movetext of an adjacent
    /// tagless game.
    #[test]
    fn test_delete_preserves_adjacent_tagless_game() {
        let path = write_pgn(
            "[Event \"First\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n\n1. d4 d5 *\n\n[Event \"Third\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n\n1. c4 c5 *\n",
        );
        let mut db = PgnDatabase::open(&path).unwrap();
        let tagless_before = db.raw_game_text(1).unwrap().to_string();

        db.delete_game(2).unwrap();

        assert_eq!(db.game_count(), 2);
        assert_eq!(db.raw_game_text(1).unwrap(), tagless_before);
        assert!(tagless_before.contains("1. d4 d5 *"));

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 2);
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        assert_eq!(reopened.get_game(1).unwrap().moves, vec!["d2d4", "d7d5"]);
        assert_eq!(
            reopened.get_game(0).unwrap().tags.event.as_deref(),
            Some("First")
        );
    }

    /// Saving a game that sits after a tagless game must splice exactly its
    /// own range and leave the neighbor's bytes untouched.
    #[test]
    fn test_save_game_after_tagless_neighbor_splices_own_range() {
        let path = write_pgn(
            "[Event \"First\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n\n1. d4 d5 *\n\n[Event \"Third\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n\n1. c4 c5 *\n",
        );
        let mut db = PgnDatabase::open(&path).unwrap();
        let tagless_before = db.raw_game_text(1).unwrap().to_string();
        let tags = db.games[2].tags.clone();
        let raw_tags = db.get_game_edit(2).unwrap().raw_tags;

        let mut e4 = mv("e4", "e2e4");
        e4.nags.push(1);
        db.save_game(
            2,
            &GameEdit {
                raw_tags,
                tags,
                annotations: crate::AnnotatedGame {
                    initial_comment: None,
                    initial_tags: Vec::new(),
                    moves: vec![e4, mv("c5", "c7c5")],
                },
            },
        )
        .unwrap();

        assert_eq!(db.raw_game_text(1).unwrap(), tagless_before);
        assert_eq!(db.game_count(), 3);
        let saved = db.get_game(2).unwrap();
        assert_eq!(saved.moves, vec!["e2e4", "c7c5"]);
        assert_eq!(saved.moves.len(), 2);
    }

    #[test]
    fn test_get_game() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();

        let g = db.get_game(1).unwrap();
        assert_eq!(g.id, PgnGameIndex(1));
        assert_eq!(g.moves, vec!["d2d4", "d7d5", "c2c4", "e7e6"]);
        assert!(db.get_game(99).is_none());
    }

    #[test]
    fn test_load_game_view() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();

        let view = db.load_game_view(0).unwrap();
        assert_eq!(view.game_id, 0);
        assert_eq!(view.tags.white, "Player A");
        assert_eq!(view.tags.result, "1-0");
        assert_eq!(view.tree.san, "");
        assert_eq!(view.clock_tag, "clkc");

        let mut board = crate::BoardState::new(Some(&view.initial_fen)).unwrap();
        let mut node = &view.tree;
        let mut plys = 0;
        while let Some(child) = node.children.first() {
            node = child;
            board.apply_uci(&node.uci).unwrap();
            plys += 1;
        }
        assert_eq!(plys, 4);
    }

    #[test]
    fn test_load_game_view_exposes_custom_tags_including_time_control() {
        let path = write_pgn(
            r#"[Event "Ruy Lopez"]
[Site "Test"]
[Date "2026.01.01"]
[Round "1"]
[White "Player A"]
[Black "Player B"]
[Result "1-0"]
[TimeControl "300+3"]
[Annotator "Someone"]

1. e4 e5 2. Nf3 Nc6 1-0
"#,
        );
        let db = PgnDatabase::open(&path).unwrap();

        let view = db.load_game_view(0).unwrap();
        assert_eq!(
            view.tags.custom_tags,
            vec![
                ("TimeControl".to_string(), "300+3".to_string()),
                ("Annotator".to_string(), "Someone".to_string()),
            ]
        );
    }

    #[test]
    fn test_load_game_view_uses_most_frequent_clock_tag() {
        let path = write_pgn(
            "[White \"Player\"]\n[Black \"Opponent\"]\n\n1. e4 {[%clk 0:01:00]} e5 {[%clkc 0:02:00]} 2. Nf3 {[%clk 0:00:30]} *\n",
        );
        let db = PgnDatabase::open(&path).unwrap();

        assert_eq!(db.load_game_view(0).unwrap().clock_tag, "clk");
    }

    #[test]
    fn test_save_game_annotations_preserves_other_games_verbatim() {
        let path = write_pgn(THREE_GAMES);
        let original = std::fs::read(&path).unwrap();

        let mut db = PgnDatabase::open(&path).unwrap();
        let game0_start = db.starts[0];
        let game1_start = db.starts[1];

        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let mut d4 = mv("d4", "d2d4");
        d4.comment = Some("alt".into());
        e4.variations.push(vec![d4, mv("d5", "d7d5")]);
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![e4, mv("e5", "e7e5"), mv("Nf3", "g1f3"), mv("Nc6", "b8c6")],
        };

        let tags = db.games[0].tags.clone();
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();

        let after = std::fs::read(&path).unwrap();
        // Games 1 and 2 keep their original bytes: everything from the new
        // start of game 1 onwards equals the original bytes from the old
        // start of game 1.
        let new_game1_start = db.starts[1];
        assert_eq!(&after[new_game1_start..], &original[game1_start..]);
        // Game 0's span changed.
        assert_ne!(
            &after[..new_game1_start],
            &original[game0_start..game1_start]
        );
    }

    #[test]
    fn test_save_game_roundtrip_annotations() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let mut d4 = mv("d4", "d2d4");
        d4.nags = vec![5];
        let mut d5 = mv("d5", "d7d5");
        d5.variations.push(vec![mv("e6", "e7e6")]);
        e4.variations.push(vec![d4, d5]);
        let annotations = crate::AnnotatedGame {
            initial_comment: Some("open".into()),
            initial_tags: Vec::new(),
            moves: vec![e4, mv("e5", "e7e5")],
        };

        let tags = db.games[0].tags.clone();
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();
        assert_eq!(db.game_count(), 3);

        let view = db.load_game_view(0).unwrap();
        assert_eq!(view.initial_comment.as_deref(), Some("open"));
        let roundtrip = annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(roundtrip.initial_comment.as_deref(), Some("open"));
        assert_eq!(roundtrip.moves[0].nags, vec![1]);
        assert_eq!(roundtrip.moves[0].comment.as_deref(), Some("nice"));
        assert_eq!(roundtrip.moves[0].variations.len(), 1);
        assert_eq!(roundtrip.moves[0].variations[0][0].nags, vec![5]);

        // Persists across reopen.
        let reopened = PgnDatabase::open(&path).unwrap();
        let rv = reopened.load_game_view(0).unwrap();
        assert_eq!(rv.initial_comment.as_deref(), Some("open"));
    }

    #[test]
    fn test_create_game_empty() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let id = db
            .create_game(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                &GameTags {
                    white: Some("Alice".into()),
                    black: Some("Bob".into()),
                    result: Some(GameResult::Unknown),
                    ..Default::default()
                },
                &[],
                &crate::AnnotatedGame {
                    initial_comment: None,
                    initial_tags: Vec::new(),
                    moves: vec![],
                },
            )
            .unwrap();
        assert_eq!(id, 3);
        assert_eq!(db.game_count(), 4);

        let view = db.load_game_view(3).unwrap();
        assert_eq!(view.tags.white, "Alice");
        assert_eq!(view.tree.children.len(), 0);

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 4);
        let rv = reopened.load_game_view(3).unwrap();
        assert_eq!(rv.tags.white, "Alice");
        assert_eq!(rv.tree.children.len(), 0);
    }

    #[test]
    fn test_create_game_with_moves_and_annotations() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let annotations = crate::AnnotatedGame {
            initial_comment: Some("open".into()),
            initial_tags: Vec::new(),
            moves: vec![e4, mv("e5", "e7e5")],
        };

        let id = db
            .create_game(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                &GameTags {
                    white: Some("Alice".into()),
                    black: Some("Bob".into()),
                    result: Some(GameResult::WhiteWins),
                    ..Default::default()
                },
                &[],
                &annotations,
            )
            .unwrap();
        assert_eq!(id, 3);

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 4);
        let view = reopened.load_game_view(3).unwrap();
        assert_eq!(view.initial_comment.as_deref(), Some("open"));
        assert_eq!(view.tags.white, "Alice");
        assert_eq!(view.tree.children.len(), 1);
        assert_eq!(view.tree.children[0].san, "e4");
        assert_eq!(view.tree.children[0].children[0].uci, "e7e5");
        let roundtrip = annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(roundtrip.moves[0].nags, vec![1]);
        assert_eq!(roundtrip.moves[0].comment.as_deref(), Some("nice"));

        // Other games untouched.
        let g = reopened.get_game(0).unwrap();
        assert_eq!(g.moves, vec!["e2e4", "e7e5", "g1f3", "b8c6"]);
    }

    #[test]
    fn test_create_game_uses_given_initial_fen() {
        let path = write_pgn("");
        let mut db = PgnDatabase::open(&path).unwrap();

        let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 4 3";
        db.create_game(
            fen,
            &GameTags {
                white: Some("Alice".into()),
                ..Default::default()
            },
            &[],
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![mv("d4", "d2d4")],
            },
        )
        .unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 1);
        let view = reopened.load_game_view(0).unwrap();
        assert_eq!(view.initial_fen, fen);
        assert_eq!(view.tree.children.len(), 1);
    }

    #[test]
    fn test_create_game_persists_variant_chess960_tag() {
        // The viewer auto-adds `Variant "Chess960"` to the draft for strict
        // 960 starts; creating the game must carry it into the file next to
        // the FEN/SetUp pair.
        let path = write_pgn("");
        let mut db = PgnDatabase::open(&path).unwrap();

        let fen960 = "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1";
        let raw_tags = vec![("Variant".to_string(), "Chess960".to_string())];
        db.create_game(
            fen960,
            &GameTags {
                white: Some("Alice".into()),
                ..Default::default()
            },
            &raw_tags,
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![],
            },
        )
        .unwrap();

        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(text.contains("[Variant \"Chess960\"]\n"), "{text}");
        assert!(text.contains("[SetUp \"1\"]\n"), "{text}");

        let reopened = PgnDatabase::open(&path).unwrap();
        let view = reopened.load_game_view(0).unwrap();
        assert_eq!(view.initial_fen, fen960);
        assert_eq!(view.tags.custom_tags, raw_tags);
    }

    #[test]
    fn test_save_game_replaces_variant_tag_wholesale() {
        // Deleting the auto-added Variant tag in the metadata dialog must
        // stick: the dialog's custom list replaces the stored one.
        let path = write_pgn("");
        let mut db = PgnDatabase::open(&path).unwrap();

        let fen960 = "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1";
        db.create_game(
            fen960,
            &GameTags {
                white: Some("Alice".into()),
                ..Default::default()
            },
            &[("Variant".to_string(), "Chess960".to_string())],
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![],
            },
        )
        .unwrap();

        let mut edit = db.get_game_edit(0).unwrap();
        edit.raw_tags = vec![];
        db.save_game(0, &edit).unwrap();

        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(!text.contains("[Variant"), "{text}");
        assert!(text.contains("[SetUp \"1\"]\n"), "{text}");
        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.load_game_view(0).unwrap().tags.custom_tags.is_empty());
    }

    #[test]
    fn test_save_game_mainline_edit() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![mv("d4", "d2d4"), mv("d5", "d7d5")],
        };
        let tags = db.games[1].tags.clone();
        let raw_tags = db.get_game_edit(1).unwrap().raw_tags;
        db.save_game(
            1,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        let g = reopened.get_game(1).unwrap();
        assert_eq!(g.moves, vec!["d2d4", "d7d5"]);
        // Other games unaffected.
        assert_eq!(reopened.get_game(2).unwrap().moves.len(), 7);
        assert_eq!(reopened.get_game(0).unwrap().moves.len(), 4);
    }

    #[test]
    fn test_save_game_updates_tags() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut tags = db.games[2].tags.clone();
        tags.white = Some("Renamed".into());
        tags.result = Some(GameResult::Draw);
        let mut board = crate::BoardState::new(None).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: db
                .get_game(2)
                .unwrap()
                .moves
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        let raw_tags = db.get_game_edit(2).unwrap().raw_tags;
        db.save_game(
            2,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        let g = reopened.get_game(2).unwrap();
        assert_eq!(g.tags.white.as_deref(), Some("Renamed"));
        assert_eq!(g.tags.result, Some(GameResult::Draw));
    }

    #[test]
    fn test_save_game_out_of_range() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![],
        };
        let tags = db.games[0].tags.clone();
        assert!(
            db.save_game(
                99,
                &GameEdit {
                    raw_tags: vec![],
                    tags,
                    annotations
                }
            )
            .is_err()
        );
    }

    #[test]
    fn test_save_game_rejects_illegal_move() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![mv("Qh3", "d1h3")],
        };
        let tags = db.games[0].tags.clone();
        assert!(
            db.save_game(
                0,
                &GameEdit {
                    raw_tags: vec![],
                    tags,
                    annotations
                }
            )
            .is_err()
        );
    }

    #[test]
    fn test_save_game_rejects_san_uci_mismatch() {
        // The SAN "e4" re-parses to e2e4, which disagrees with the annotated
        // UCI d2d4, so the re-parse safety net must refuse to write the file.
        let path = write_pgn(THREE_GAMES);
        let before = std::fs::read(&path).unwrap();
        let mut db = PgnDatabase::open(&path).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![mv("e4", "d2d4")],
        };
        let tags = db.games[0].tags.clone();
        let err = db
            .save_game(
                0,
                &GameEdit {
                    raw_tags: vec![],
                    tags,
                    annotations,
                },
            )
            .unwrap_err();
        assert!(
            err.to_string().contains("does not re-parse cleanly"),
            "{err}"
        );
        // Nothing was written.
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn test_parse_errors_reported() {
        let pgn = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "*"]

1. e4 Qh3 e5 *

[Event "C"]
[White "E"]
[Black "F"]
[Result "*"]

1. d4 d5 *
"#;
        let path = write_pgn(pgn);
        let db = PgnDatabase::open(&path).unwrap();
        assert_eq!(db.errors().len(), 1);
        assert_eq!(db.errors()[0].0, 2);
        assert_eq!(db.game_count(), 2);

        // Game 1 is the errored section; game 0 and game 2 must still map to
        // their own sections, so saving game 0 rewrites only that section.
        let game2_section = db.games[1].start;
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[game2_section..game2_section + 11], b"[Event \"C\"]");

        let mut db = db;
        let mut board = crate::BoardState::new(None).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: db
                .get_game(0)
                .unwrap()
                .moves
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        let tags = db.games[0].tags.clone();
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();
        assert!(db.errors().is_empty());
        assert_eq!(db.game_count(), 2);
        assert_eq!(db.get_game(1).unwrap().moves, vec!["d2d4", "d7d5"]);
    }

    #[test]
    fn test_starts_match_game_count_plus_errors() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();
        assert_eq!(
            db.starts.len(),
            db.game_count() as usize + db.errors().len()
        );
        // Starts point at the first tag of each game.
        let bytes = std::fs::read(&path).unwrap();
        for &s in &db.starts {
            assert_eq!(bytes[s], b'[');
        }
    }

    #[test]
    fn test_open_missing_file_errors() {
        let path = std::env::temp_dir()
            .join("chess_browser_pgn_db_test")
            .join(format!(
                "missing_{}.pgn",
                TEST_COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
        assert!(PgnDatabase::open(&path).is_err());
    }

    #[test]
    fn open_existing_reports_missing_pgn_file() {
        let path = std::env::temp_dir().join(format!(
            "chess_browser_missing_source_{}.pgn",
            TEST_COUNTER.fetch_add(1, Ordering::SeqCst)
        ));

        assert!(matches!(
            PgnDatabase::open_existing(&path),
            Err(ChessBrowserError::PgnFileNotFound(message))
                if message == path.display().to_string()
        ));
    }

    #[test]
    fn test_save_game_roundtrip_fen() {
        let pgn = r#"[Event "FEN Game"]
[FEN "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 1 3"]
[White "A"]
[Black "B"]
[Result "*"]

1... Nf6 2. d3 *
"#;
        let path = write_pgn(pgn);
        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 1);
        let g0 = db.get_game(0).unwrap();
        assert_eq!(g0.moves, vec!["g8f6", "d2d3"]);
        assert_eq!(
            g0.initial_fen,
            "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 1 3"
        );

        let mut board = crate::BoardState::new(Some(&g0.initial_fen)).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: g0
                .moves
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags: g0.tags,
                annotations,
            },
        )
        .unwrap();

        // The FEN tag appears exactly once, and castling rights survive.
        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(text.matches("[FEN").count(), 1, "{text}");

        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        let rg = reopened.get_game(0).unwrap();
        assert_eq!(rg.moves, vec!["g8f6", "d2d3"]);
        assert_eq!(rg.initial_fen, g0.initial_fen);
    }

    #[test]
    fn test_save_game_roundtrip_exotic_moves() {
        // En passant, promotion, and long castling all round-trip through
        // save + reopen.
        let pgn = r#"[Event "EP"]
[White "A"]
[Black "B"]
[Result "*"]

1. e4 e6 2. Nf3 d5 3. e5 f5 4. exf6 *

[Event "Promo"]
[White "A"]
[Black "B"]
[Result "*"]

1. h4 a6 2. h5 a5 3. h6 a4 4. hxg7 a3 5. gxh8=Q *

[Event "Castle"]
[White "A"]
[Black "B"]
[Result "*"]

1. d4 d5 2. Nc3 Nf6 3. Bf4 Bf5 4. Qd2 Qd7 5. O-O-O *
"#;
        let expected = [
            vec!["e2e4", "e7e6", "g1f3", "d7d5", "e4e5", "f7f5", "e5f6"],
            vec![
                "h2h4", "a7a6", "h4h5", "a6a5", "h5h6", "a5a4", "h6g7", "a4a3", "g7h8q",
            ],
            vec![
                "d2d4", "d7d5", "b1c3", "g8f6", "c1f4", "c8f5", "d1d2", "d8d7", "e1c1",
            ],
        ];
        let path = write_pgn(pgn);
        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 3);
        for (i, exp) in expected.iter().enumerate() {
            assert_eq!(db.get_game(i as u32).unwrap().moves, *exp);
        }

        for i in 0..3 {
            let g = db.get_game(i).unwrap();
            let mut board = crate::BoardState::new(Some(&g.initial_fen)).unwrap();
            let annotations = crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: g
                    .moves
                    .iter()
                    .map(|uci| {
                        let san = board.san_for_uci(uci).unwrap();
                        board.apply_uci(uci).unwrap();
                        mv(&san, uci)
                    })
                    .collect(),
            };
            let raw_tags = db.get_game_edit(i).unwrap().raw_tags;
            db.save_game(
                i,
                &GameEdit {
                    raw_tags,
                    tags: g.tags,
                    annotations,
                },
            )
            .unwrap();
        }

        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        for (i, exp) in expected.iter().enumerate() {
            assert_eq!(reopened.get_game(i as u32).unwrap().moves, *exp);
        }
    }

    #[test]
    fn test_save_game_roundtrip_encoding() {
        // CRLF line endings, a `%` line comment, comments containing `[`,
        // and tag values containing `[`/`]` all survive save + reopen.
        let pgn = "% leading comment\r\n\
[Event \"CRLF Test\"]\r\n\
[Site \"a [b] c\"]\r\n\
[White \"X\"]\r\n\
[Black \"Y\"]\r\n\
[Result \"*\"]\r\n\
\r\n\
{ pre-game [ comment }\r\n\
1. e4 { in-game [ comment } e5 *\r\n\
\r\n\
[Event \"Second\"]\r\n\
[White \"A\"]\r\n\
[Black \"B\"]\r\n\
[Result \"1-0\"]\r\n\
\r\n\
1. d4 d5 2. c4 e6 1-0\r\n";
        let path = write_pgn(pgn);
        let original = std::fs::read(&path).unwrap();
        assert!(original.windows(2).any(|w| w == b"\r\n"));

        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 2);
        let g0 = db.get_game(0).unwrap();
        assert_eq!(g0.tags.site.as_deref(), Some("a [b] c"));
        assert_eq!(g0.moves, vec!["e2e4", "e7e5"]);

        let mut board = crate::BoardState::new(Some(&g0.initial_fen)).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: g0
                .moves
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags: g0.tags,
                annotations,
            },
        )
        .unwrap();

        let after = std::fs::read(&path).unwrap();
        // Game 1's original CRLF bytes are preserved verbatim.
        assert!(after.windows(2).any(|w| w == b"\r\n"));
        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        assert_eq!(reopened.game_count(), 2);
        assert_eq!(
            reopened.get_game(0).unwrap().tags.site.as_deref(),
            Some("a [b] c")
        );
        assert_eq!(reopened.get_game(0).unwrap().moves, vec!["e2e4", "e7e5"]);
        assert_eq!(
            reopened.get_game(1).unwrap().moves,
            vec!["d2d4", "d7d5", "c2c4", "e7e6"]
        );
    }

    #[test]
    fn test_open_and_save_with_bom() {
        let pgn = "\u{feff}[Event \"BOM\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n\n[Event \"Two\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n\n1. d4 d5 *\n";
        let path = write_pgn(pgn);
        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count(), 2);

        let g0 = db.get_game(0).unwrap();
        let mut board = crate::BoardState::new(Some(&g0.initial_fen)).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: g0
                .moves
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        let raw_tags = db.get_game_edit(0).unwrap().raw_tags;
        db.save_game(
            0,
            &GameEdit {
                raw_tags,
                tags: g0.tags,
                annotations,
            },
        )
        .unwrap();

        let after = std::fs::read(&path).unwrap();
        assert_eq!(&after[..3], b"\xef\xbb\xbf");
        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        assert_eq!(reopened.game_count(), 2);
    }

    #[test]
    fn test_save_game_empty_mainline() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let tags = db.games[1].tags.clone();
        let raw_tags = db.get_game_edit(1).unwrap().raw_tags;
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![],
        };
        db.save_game(
            1,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());

        let reopened = PgnDatabase::open(&path).unwrap();
        assert!(reopened.errors().is_empty(), "{:?}", reopened.errors());
        assert_eq!(reopened.game_count(), 3);
        assert!(reopened.get_game(1).unwrap().moves.is_empty());
        // Siblings untouched.
        assert_eq!(reopened.get_game(0).unwrap().moves.len(), 4);
        assert_eq!(reopened.get_game(2).unwrap().moves.len(), 7);
    }

    #[test]
    fn test_unterminated_comment_aborts_open() {
        // Inherited pgn-reader limitation: an unterminated `{` comment is
        // reported as a hard error, so the whole file read aborts and the
        // database refuses to open (games after the comment would be lost).
        let pgn = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "*"]

1. e4 { unterminated comment
[Event "B"]
[White "C"]
[Black "D"]
[Result "*"]

1. d4 d5 *
"#;
        let path = write_pgn(pgn);
        assert!(PgnDatabase::open(&path).is_err());
    }

    #[test]
    fn test_edit_roundtrip_drops_checkmate_suffix() {
        // SANs rebuilt from the board (the GUI edit path) omit `+`/`#`, so the
        // movetext of an edited game no longer shows the checkmate marker. The
        // game itself is unchanged; suffixes are intentionally not re-derived.
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let view = db.load_game_view(2).unwrap();
        let annotations = annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        let tags = db.games[2].tags.clone();
        let raw_tags = db.get_game_edit(2).unwrap().raw_tags;
        db.save_game(
            2,
            &GameEdit {
                raw_tags,
                tags,
                annotations,
            },
        )
        .unwrap();

        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(!text.contains("Qxf7#"), "{text}");
        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.get_game(2).unwrap().moves.len(), 7);
    }

    #[test]
    fn test_save_game_roundtrip_custom_tags() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut edit = db.get_game_edit(0).unwrap();
        edit.raw_tags.push(("Annotator".into(), "Me".into()));
        edit.tags.event = Some("Renamed".into());
        db.save_game(0, &edit).unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(
            reopened.get_game(0).unwrap().tags.event.as_deref(),
            Some("Renamed")
        );
        let raw = reopened.get_game_edit(0).unwrap().raw_tags;
        assert!(
            raw.iter().any(|(k, v)| k == "Annotator" && v == "Me"),
            "{raw:?}"
        );
        assert!(reopened.get_game_edit(99).is_none());
        // Siblings untouched.
        assert_eq!(reopened.get_game(2).unwrap().moves.len(), 7);
    }

    #[test]
    fn test_save_game_fen_position_immutable() {
        // A starting position is never editable: even a caller-supplied FEN
        // tag in raw_tags must not move the position on disk.
        let pgn = r#"[Event "FEN Game"]
[FEN "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 1 3"]
[White "A"]
[Black "B"]
[Result "*"]

1... Nf6 2. d3 *
"#;
        let path = write_pgn(pgn);
        let mut db = PgnDatabase::open(&path).unwrap();
        let original_fen = db.get_game(0).unwrap().initial_fen;

        let mut edit = db.get_game_edit(0).unwrap();
        edit.raw_tags.push((
            "FEN".into(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
        ));
        db.save_game(0, &edit).unwrap();

        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(text.matches("[FEN").count(), 1, "{text}");
        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.get_game(0).unwrap().initial_fen, original_fen);
        assert_eq!(reopened.get_game(0).unwrap().moves, vec!["g8f6", "d2d3"]);
    }

    #[test]
    fn test_save_game_with_initial_fen_replaces_position() {
        // "Set up position": an explicit initial_fen replaces the stored one.
        // The GUI sends the position with an empty mainline (all moves were
        // erased in the viewer), so the saved game keeps the new FEN, no
        // moves, and gains exactly one FEN/SetUp tag pair. Siblings keep
        // their original bytes.
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let new_fen = "8/8/8/8/8/8/8/K1k5 w - - 0 1".to_string();
        let sibling_moves = db.get_game(1).unwrap().moves.clone();
        let mut edit = db.get_game_edit(0).unwrap();
        edit.annotations.moves.clear();
        db.save_game_with_initial_fen(0, &edit, &new_fen).unwrap();

        let text = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(text.matches("[FEN").count(), 1, "{text}");
        assert_eq!(text.matches("[SetUp").count(), 1, "{text}");
        assert!(text.contains(&format!("[FEN \"{new_fen}\"]")), "{text}");
        assert!(text.contains("[SetUp \"1\"]"), "{text}");

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.get_game(0).unwrap().initial_fen, new_fen);
        assert!(reopened.get_game(0).unwrap().moves.is_empty());
        // Siblings untouched.
        assert_eq!(reopened.get_game(1).unwrap().moves, sibling_moves);
    }

    #[test]
    fn test_save_game_refuses_when_file_changed_on_disk() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let external = r#"[Event "External"]
[White "X"]
[Black "Y"]
[Result "*"]

1. e4 e5 *
"#;
        std::fs::write(&path, external).unwrap();

        let err = db.save_game(0, &db.get_game_edit(0).unwrap()).unwrap_err();
        assert!(err.to_string().contains("changed on disk"), "{err}");
        // Nothing was written; the external content is intact.
        assert_eq!(std::fs::read(&path).unwrap(), external.as_bytes());

        // After a reload the snapshot matches again and saving works.
        let mut db = PgnDatabase::open(&path).unwrap();
        db.save_game(0, &db.get_game_edit(0).unwrap()).unwrap();
    }

    #[test]
    fn test_delete_game_removes_game_and_shifts_indices() {
        let path = write_pgn(THREE_GAMES);
        let original = std::fs::read(&path).unwrap();
        let mut db = PgnDatabase::open(&path).unwrap();
        let game1_start = db.starts[1];
        let game2_start = db.starts[2];

        db.delete_game(1).unwrap();

        assert_eq!(db.game_count(), 2);
        assert_eq!(
            db.get_game(0).unwrap().tags.white.as_deref(),
            Some("Player A")
        );
        assert_eq!(
            db.get_game(1).unwrap().tags.white.as_deref(),
            Some("Player E")
        );
        assert!(db.get_game(2).is_none());

        // The surviving games' original bytes are preserved verbatim.
        let after = std::fs::read(&path).unwrap();
        assert_eq!(&after[..game1_start], &original[..game1_start]);
        assert_eq!(&after[game1_start..], &original[game2_start..]);

        // Persists across reopen.
        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 2);
        assert_eq!(reopened.get_game(1).unwrap().moves.len(), 7);
    }

    #[test]
    fn test_delete_last_game_and_first_game() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        db.delete_game(2).unwrap();
        assert_eq!(db.game_count(), 2);
        assert!(db.get_game(2).is_none());

        db.delete_game(0).unwrap();
        assert_eq!(db.game_count(), 1);
        assert_eq!(
            db.get_game(0).unwrap().tags.white.as_deref(),
            Some("Player C")
        );

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count(), 1);
        assert_eq!(
            reopened.get_game(0).unwrap().tags.white.as_deref(),
            Some("Player C")
        );
    }

    #[test]
    fn test_delete_game_out_of_range() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(db.delete_game(99).is_err());
        assert_eq!(db.game_count(), 3);
    }

    #[test]
    fn test_delete_game_refuses_when_file_changed_on_disk() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let external = r#"[Event "External"]
[White "X"]
[Black "Y"]
[Result "*"]

1. e4 e5 *
"#;
        std::fs::write(&path, external).unwrap();

        let err = db.delete_game(0).unwrap_err();
        assert!(err.to_string().contains("changed on disk"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), external.as_bytes());
    }

    #[test]
    fn test_raw_game_text_slices_exact_bytes() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();

        let first = db.raw_game_text(0).unwrap();
        assert!(first.starts_with("[Event \"Ruy Lopez\"]"));
        assert!(first.trim_end().ends_with("1-0"));
        assert!(!first.contains("Queen's Gambit"));

        let last = db.raw_game_text(2).unwrap();
        assert!(last.starts_with("[Event \"Scholar's Mate\"]"));
        assert!(last.ends_with("Qxf7# 1-0\n"));

        assert!(db.raw_game_text(3).is_none());
    }

    #[test]
    fn test_append_pgn_text_appends_all_games_preserving_custom_tags() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let pasted = r#"[Event "Pastie"]
[Site "Clipboard"]
[Date "2026.02.02"]
[Round "1"]
[White "X"]
[Black "Y"]
[Result "1-0"]
[CustomTag "keep-me"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "Pastie 2"]
[White "Y"]
[Black "X"]
[Result "*"]

1. d4 d5 *
"#;

        let (added, errors) = db.append_pgn_text(pasted).unwrap();
        assert_eq!(added, 2);
        assert!(errors.is_empty(), "{errors:?}");

        assert_eq!(db.game_count(), 5);
        let edit = db.get_game_edit(3).unwrap();
        assert_eq!(edit.tags.event.as_deref(), Some("Pastie"));
        assert!(
            edit.raw_tags
                .iter()
                .any(|(k, v)| k == "CustomTag" && v == "keep-me")
        );
        assert_eq!(edit.tags.white.as_deref(), Some("X"));
        assert!(
            db.raw_game_text(4)
                .unwrap()
                .starts_with("[Event \"Pastie 2\"]")
        );

        let reparsed = PgnDatabase::open(&path).unwrap();
        assert_eq!(reparsed.game_count(), 5);
        assert!(
            reparsed
                .raw_game_text(3)
                .unwrap()
                .contains("[CustomTag \"keep-me\"]")
        );
    }

    #[test]
    fn test_append_pgn_text_reports_unparseable_sections() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let pasted = r#"[Event "Good"]
[White "A"]
[Black "B"]
[Result "*"]

1. e4 e5 *

[Event "Broken"]
[White "C"]
[Black "D"]
[Result "*"]

1. e4 Qh3 *
"#;

        let (added, errors) = db.append_pgn_text(pasted).unwrap();
        assert_eq!(added, 1);
        assert_eq!(db.game_count(), 4);
        assert!(!errors.is_empty());
        assert!(errors.iter().any(|(n, _)| *n == 2), "{errors:?}");
    }

    #[test]
    fn test_mapped_file_matches_owned_behavior() {
        // A file above `OWNED_MAX_BYTES` takes the mmap branch on open; every
        // read/splice operation must behave exactly like the owned path.
        let one_game = "[Event \"Big\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n\n";
        // Stay well above the owned/mapped boundary so deleting one game
        // cannot drop the file back into owned-copy territory.
        let repeats = FileBytes::OWNED_MAX_BYTES as usize / one_game.len() + 1000;
        let path = write_pgn(&one_game.repeat(repeats));

        let mut db = PgnDatabase::open(&path).unwrap();
        assert!(
            matches!(db.file_bytes, FileBytes::Mapped(_)),
            "expected the mmap backing store"
        );
        assert!(db.errors().is_empty(), "{:?}", db.errors());
        assert_eq!(db.game_count() as usize, repeats);

        // Catalog summaries and lazy per-game parses both come from the map.
        assert_eq!(db.list_games()[0].white.as_deref(), Some("A"));
        let last = db.game_count() - 1;
        assert_eq!(
            db.get_game(last).unwrap().moves,
            vec!["e2e4", "e7e5", "g1f3", "b8c6"]
        );
        assert!(db.raw_game_text(0).unwrap().starts_with("[Event \"Big\"]"));

        // A splice rewrites the file atomically and must re-map the new
        // inode, keeping the database usable afterwards.
        let edit = db.get_game_edit(last).unwrap();
        db.save_game(last, &edit).unwrap();
        assert!(matches!(db.file_bytes, FileBytes::Mapped(_)));
        assert_eq!(db.game_count() as usize, repeats);
        assert_eq!(
            db.get_game(last).unwrap().moves,
            vec!["e2e4", "e7e5", "g1f3", "b8c6"]
        );

        db.delete_game(0).unwrap();
        assert_eq!(db.game_count() as usize, repeats - 1);
        assert!(matches!(db.file_bytes, FileBytes::Mapped(_)));

        let reopened = PgnDatabase::open(&path).unwrap();
        assert_eq!(reopened.game_count() as usize, repeats - 1);
    }

    #[test]
    fn test_list_players_and_events_mirror_cbdb_semantics() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let players = db.list_players();
        assert_eq!(
            players.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            [
                "Player A", "Player B", "Player C", "Player D", "Player E", "Player F"
            ]
        );
        assert!(players.iter().all(|p| p.games == 1));

        let events = db.list_events();
        assert_eq!(
            events.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Queen's Gambit", "Ruy Lopez", "Scholar's Mate"]
        );
        assert_eq!(events[1].games, 1);
        assert_eq!(
            (events[1].year_from, events[1].year_to),
            (Some(2026), Some(2026))
        );

        // A second "Ruy Lopez" game by an existing player widens the year
        // range and the player's count without adding rows.
        db.create_game(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            &GameTags {
                white: Some("Player A".into()),
                black: Some("Player B".into()),
                event: Some("Ruy Lopez".into()),
                date: Some(GameDate {
                    year: Some(2027),
                    month: None,
                    day: None,
                }),
                result: Some(GameResult::Unknown),
                ..Default::default()
            },
            &[],
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![mv("e4", "e2e4")],
            },
        )
        .unwrap();

        let players = db.list_players();
        let a = players.iter().find(|p| p.name == "Player A").unwrap();
        assert_eq!(a.games, 2);

        let events = db.list_events();
        let ruy = events.iter().find(|e| e.name == "Ruy Lopez").unwrap();
        assert_eq!((ruy.year_from, ruy.year_to), (Some(2026), Some(2027)));
    }

    /// End-to-end randomized differential: the same generated dataset is
    /// loaded into a real SQLite metadata table and into a real PGN file, and
    /// every parity-safe query must select identical id sets (and totals)
    /// through `metadata_db` and `PgnDatabase::page_games`. Query semantics on
    /// both sides come from the shared `filter_tree` compilation; only
    /// divergence-class queries are excluded (see `filter_tree::testgen`).
    /// Deterministic via fixed xorshift seeds — no external PRNG dependency.
    #[test]
    fn randomized_catalog_page_matches_cbdb_sql() {
        use crate::filter_tree::testgen::{self, XorShift};
        use crate::metadata_db::MetadataDb;
        use crate::types::ListParams;

        let games = testgen::dataset(false);
        assert!(
            games.iter().all(|g| g.moves <= u16::MAX as u32),
            "PGN-leg dataset must keep move counts storable in metadata rows"
        );

        let dir = tempfile::tempdir().unwrap();
        let mut sql_db = MetadataDb::open(dir.path()).unwrap();
        let mut pgn_text = String::new();
        for (i, game) in games.iter().enumerate() {
            sql_db.append(i as u32, &game.tags, game.moves as u16).unwrap();
            sql_db.update_opening_keys(&[(i as u32, game.opening())]).unwrap();
            pgn_text.push_str(&testgen::game_to_pgn(game));
        }
        let pgn_path = dir.path().join("parity.pgn");
        std::fs::write(&pgn_path, &pgn_text).unwrap();

        let pgn_db = PgnDatabase::open(&pgn_path).unwrap();
        assert!(pgn_db.errors().is_empty(), "{:?}", pgn_db.errors());
        assert_eq!(pgn_db.game_count(), games.len() as u32);
        // Sanity: catalog summaries must mirror the SQL rows exactly.
        for (i, game) in games.iter().enumerate() {
            let listed = &pgn_db.list_games()[i];
            assert_eq!(listed.moves, game.moves, "game {i} ply count");
            assert_eq!(listed.white.as_deref(), game.tags.white.as_deref());
            assert_eq!(listed.black.as_deref(), game.tags.black.as_deref());
            assert_eq!(listed.white_elo, game.tags.white_elo);
            assert_eq!(listed.black_elo, game.tags.black_elo);
            assert_eq!(listed.event.as_deref(), game.tags.event.as_deref());
            assert_eq!(listed.site.as_deref(), game.tags.site.as_deref());
            assert_eq!(listed.round.as_deref(), game.tags.round.as_deref());
            assert_eq!(listed.result, game.tags.result);
            assert_eq!(listed.date, game.tags.date);
            assert_eq!(listed.opening, game.opening(), "game {i} opening");
        }
        // The dataset reaches several openings, and some games none.
        let openings: std::collections::HashSet<_> =
            games.iter().map(testgen::CaseGame::opening).collect();
        assert!(openings.len() > 5 && openings.contains(&None), "{openings:?}");

        let queries: Vec<_> = {
            let mut rng = XorShift::new(0xD1FF_3D00);
            testgen::generate_queries(&mut rng, 300)
                .into_iter()
                .filter(|qc| qc.parity_safe)
                .collect()
        };
        // Guard against the classifier silently filtering everything away.
        assert!(queries.len() >= 150, "too few parity cases: {}", queries.len());

        for qc in &queries {
            let mut sql_ids: Vec<u32> = sql_db
                .search(&qc.query, None)
                .unwrap()
                .into_iter()
                .map(|id| id.0)
                .collect();
            sql_ids.sort_unstable();

            let page = PgnDatabase::page_games(
                &pgn_db,
                &qc.query,
                &ListParams {
                    sort: "id",
                    descending: false,
                    offset: 0,
                    limit: 100,
                    include_total: true,
                },
            );
            let mut pgn_ids: Vec<u32> = page.games.iter().map(|g| g.id.0).collect();
            pgn_ids.sort_unstable();

            assert_eq!(sql_ids, pgn_ids, "backend divergence for {}", qc.label);
            assert_eq!(
                sql_ids.len() as u32, page.total,
                "total mismatch for {}",
                qc.label
            );
        }
    }

    /// Four games with varied tags for paging/sort tests: dates missing on
    /// one, mixed-case names, and differing elos/move counts.
    const SORT_GAMES: &str = r#"[Event "Alpha"]
[Site "Zurich"]
[Date "2026.03.02"]
[White "bob"]
[Black "Alice"]
[WhiteElo "2700"]
[BlackElo "2600"]
[Result "1-0"]

1. e4 e5 *

[Event "beta"]
[Site "London"]
[Date "2025.12.31"]
[White "Alice"]
[Black "Bob"]
[Result "0-1"]

1. d4 d5 *

[Event "Gamma"]
[Date "2026.01.15"]
[White "Carol"]
[Black "Dave"]
[WhiteElo "2800"]
[Result "*"]

1. c4 *

[Event "delta"]
[White "Eve"]
[Black "Frank"]
[Result "1/2-1/2"]

1. f4 *
"#;

    fn sort_fixture() -> std::path::PathBuf {
        write_pgn(SORT_GAMES)
    }

    #[allow(clippy::needless_lifetimes)]
    fn full_page<'a>(sort: &'a str, descending: bool) -> crate::types::ListParams<'a> {
        crate::types::ListParams {
            sort,
            descending,
            offset: 0,
            limit: 100,
            include_total: true,
        }
    }

    #[test]
    fn test_page_games_sorts_by_column() {
        let path = sort_fixture();
        let db = PgnDatabase::open(&path).unwrap();

        // Date ascending: the dateless game sorts first, then by date.
        let by_date = db.page_games(
            &crate::types::MetadataQuery::default(),
            &full_page("date", false),
        );
        assert_eq!(by_date.total, 4);
        assert_eq!(by_date.games[0].id.0, 3, "missing date first");
        assert_eq!(by_date.games[1].id.0, 1);

        // Descending flips everything, so the dateless game moves last.
        let by_date_desc = db.page_games(
            &crate::types::MetadataQuery::default(),
            &full_page("date", true),
        );
        assert_eq!(by_date_desc.games[3].id.0, 3);
        assert_eq!(by_date_desc.games[0].id.0, 0);

        // Text sorting is case-insensitive.
        let by_white = db.page_games(
            &crate::types::MetadataQuery::default(),
            &full_page("white", false),
        );
        let whites: Vec<_> = by_white
            .games
            .iter()
            .map(|g| g.white.as_deref().unwrap())
            .collect();
        assert_eq!(whites, ["Alice", "bob", "Carol", "Eve"], "{whites:?}");

        // Numeric Elo ordering ignores games without an elo (first asc).
        let by_elo = db.page_games(
            &crate::types::MetadataQuery::default(),
            &full_page("white_elo", false),
        );
        assert_eq!(by_elo.games[0].white_elo, None);
        assert_eq!(by_elo.games.last().unwrap().white_elo, Some(2800));

        // Unknown column falls back to date semantics.
        let fallback = db.page_games(
            &crate::types::MetadataQuery::default(),
            &full_page("nonsense", false),
        );
        assert_eq!(fallback.games[0].id.0, 3);
    }

    #[test]
    fn test_page_games_pagination_covers_all_rows_exactly_once() {
        let path = sort_fixture();
        let db = PgnDatabase::open(&path).unwrap();
        let params = crate::types::ListParams {
            sort: "moves",
            descending: false,
            offset: 0,
            limit: 100,
            include_total: true,
        };
        let full: Vec<u32> = db
            .page_games(&crate::types::MetadataQuery::default(), &params)
            .games
            .iter()
            .map(|g| g.id.0)
            .collect();

        let mut paged = Vec::new();
        let mut offset = 0u64;
        loop {
            let page = db.page_games(
                &crate::types::MetadataQuery::default(),
                &crate::types::ListParams {
                    sort: "moves",
                    descending: false,
                    offset,
                    limit: 3,
                    include_total: offset == 0,
                },
            );
            if page.games.is_empty() {
                break;
            }
            assert_eq!(page.total, if offset == 0 { 4 } else { 0 });
            paged.extend(page.games.iter().map(|g| g.id.0));
            offset += 3;
        }
        assert_eq!(paged, full);

        // Offset past the end yields an empty page, not a panic.
        let tail = db.page_games(
            &crate::types::MetadataQuery::default(),
            &crate::types::ListParams {
                sort: "moves",
                descending: false,
                offset: 99,
                limit: 3,
                include_total: false,
            },
        );
        assert!(tail.games.is_empty());
        assert_eq!(tail.total, 0);
    }

    /// `from_text` must produce the same catalog as opening a file with the
    /// same bytes — without ever touching the filesystem.
    #[test]
    fn test_from_text_builds_catalog_without_a_file() {
        let db = PgnDatabase::from_text(THREE_GAMES).unwrap();
        assert!(db.errors().is_empty());
        assert_eq!(db.game_count(), 3);
        assert_eq!(db.list_games()[0].white.as_deref(), Some("Player A"));
        assert_eq!(
            db.get_game(1).unwrap().moves,
            vec!["d2d4", "d7d5", "c2c4", "e7e6"]
        );
        assert_eq!(db.raw_games_text(&[2]).len(), 1);
        assert!(db.load_game_view(0).is_ok());

        // Same parse errors as the file-backed path.
        let broken = "[Event \"Broken\"]\n[Result \"*\"]\n\n1. e4 e5 2. Qxf7# *\n";
        let db = PgnDatabase::from_text(broken).unwrap();
        assert_eq!(db.errors().len(), 1);
    }

    /// Text-built catalogs are read-only: every mutating entry point must be
    /// refused instead of failing later on a phantom file path.
    #[test]
    fn test_from_text_rejects_mutations() {
        let mut db = PgnDatabase::from_text(THREE_GAMES).unwrap();
        assert!(db.delete_game(0).is_err());
        assert!(db.delete_games(&[0, 1]).is_err());
        assert!(db.append_pgn_text(THREE_GAMES).is_err());
        assert!(
            db.save_game(
                0,
                &GameEdit {
                    raw_tags: vec![],
                    tags: GameTags::default(),
                    annotations: crate::AnnotatedGame {
                        initial_comment: None,
                        initial_tags: Vec::new(),
                        moves: vec![],
                    },
                }
            )
            .is_err()
        );
        assert!(
            db.create_game(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                &GameTags::default(),
                &[],
                &crate::AnnotatedGame {
                    initial_comment: None,
                    initial_tags: Vec::new(),
                    moves: vec![],
                },
            )
            .is_err()
        );
    }

    #[test]
    fn test_classify_text_mirrors_gui_statuses() {
        assert_eq!(
            PgnDatabase::classify_text("  \n\t ").unwrap(),
            PgnTextStatus::Empty
        );
        assert_eq!(
            PgnDatabase::classify_text("").unwrap(),
            PgnTextStatus::Empty
        );
        // Non-empty text with no game sections parses to no games/errors.
        assert_eq!(
            PgnDatabase::classify_text("%just an escape comment").unwrap(),
            PgnTextStatus::NoGames
        );
        // Fatal parse failures surface as Err.
        assert!(PgnDatabase::classify_text("[unterminated").is_err());
        assert_eq!(
            PgnDatabase::classify_text(THREE_GAMES).unwrap(),
            PgnTextStatus::Ok
        );
        let bad = "[Event \"Broken\"]\n[Result \"*\"]\n\n1. e4 e5 2. Qxf7# *\n";
        assert_eq!(
            PgnDatabase::classify_text(bad).unwrap(),
            PgnTextStatus::ParseError
        );

        for text in [
            "",
            "  \n\t ",
            "%just an escape comment",
            THREE_GAMES,
            bad,
        ] {
            let db = PgnDatabase::from_text(text).unwrap();
            assert_eq!(
                db.text_status(text),
                PgnDatabase::classify_text(text).unwrap()
            );
        }

        assert_eq!(PgnTextStatus::Empty.as_str(), "empty");
        assert_eq!(PgnTextStatus::NoGames.as_str(), "no_games");
        assert_eq!(PgnTextStatus::Ok.as_str(), "ok");
        assert_eq!(PgnTextStatus::ParseError.as_str(), "parse_error");
    }
}
