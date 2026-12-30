//! Classic CBH (ChessBase 6–16) read-only implementation.
//! Moves, metadata, and per-move annotations (`.cba` sidecar: comments,
//! NAGs, highlighted squares, arrows) plus the annotator name (`.cbc`).
//! Multimedia, source index (`.cbs`), and keys remain deferred.

mod cba;
mod cbe;
mod cbh;
mod cbp;
mod cbg;
mod cbt;
mod cbc;
mod cp1252;
mod page;

pub use cbh::{CbhEntry, CbhHeader, CBH_ENTRY_SIZE, CBH_HEADER_SIZE};
pub use cbg::DecodedGame;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::types::Color;
use crate::{ChessBrowserError, Result};

/// Standard initial position FEN, used when a game blob carries no setup.
const STANDARD_START_FEN: &str =
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Read-only handle for a classic CBH database.
/// Holds mmapped files and decoded metadata.
pub struct ClassicDb {
    stem: PathBuf,
    cbh_header: CbhHeader,
    cbh_entries: Vec<CbhEntry>,
    game_indices: Vec<u32>,
    cbg: cbg::CbgFile,
    players: cbp::PlayerIndex,
    tournaments: cbt::TournamentIndex,
    annotators: cbc::AnnotatorIndex,
    teams: cbe::TeamIndex,
    cba: Option<cba::CbaFile>,
    // Sources deferred — site data often redundant for browse.
}

impl ClassicDb {
    pub fn open(stem: &Path) -> Result<Self> {
        let cbh_path = stem.with_extension("cbh");
        let cbg_path = stem.with_extension("cbg");
        if !cbh_path.exists() {
            return Err(ChessBrowserError::DatabaseMissing(format!(
                "Missing .cbh: {}",
                cbh_path.display()
            )));
        }
        if !cbg_path.exists() {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "Missing .cbg: {}",
                cbg_path.display()
            )));
        }
        let (header, entries) = cbh::read_cbh(&cbh_path)?;
        let cbg = cbg::CbgFile::open(&cbg_path)?;
        let players = cbp::PlayerIndex::open_maybe(&stem.with_extension("cbp"))?;
        let tournaments = cbt::TournamentIndex::open_maybe(&stem.with_extension("cbt"))?;
        let annotators = cbc::AnnotatorIndex::open_maybe(&stem.with_extension("cbc"))?;
        let teams = cbe::TeamIndex::open_maybe(stem)?;
        let cba = cba::CbaFile::open_maybe(&stem.with_extension("cba"))?;
        let game_indices = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| if e.is_game() && !e.is_deleted() { Some(i as u32) } else { None })
            .collect();

        Ok(Self {
            stem: stem.to_path_buf(),
            cbh_header: header,
            cbh_entries: entries,
            game_indices,
            cbg,
            players,
            tournaments,
            annotators,
            teams,
            cba,
        })
    }

    pub fn num_games(&self) -> usize {
        self.game_indices.len()
    }

    pub fn total_records(&self) -> usize {
        self.cbh_entries.len()
    }

    pub fn game_indices(&self) -> &[u32] {
        &self.game_indices
    }

    pub fn path(&self) -> &Path {
        &self.stem
    }

    pub fn header(&self) -> &CbhHeader {
        &self.cbh_header
    }

    pub fn entry(&self, idx: usize) -> Option<&CbhEntry> {
        self.cbh_entries.get(idx)
    }

    /// Decodes moves for a game by record index (0-based in cbh file).
    pub fn decoded_moves(&self, idx: usize) -> Result<DecodedGame> {
        let entry = self.cbh_entries.get(idx).ok_or_else(|| {
            ChessBrowserError::DatabaseCorrupt(format!("CBH index out of range: {idx}"))
        })?;
        if !entry.is_game() {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "Record {idx} is not a game (guiding text)"
            )));
        }
        if entry.is_deleted() {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "Record {idx} is deleted"
            )));
        }
        self.cbg.decode_at(entry.cbg_offset())
    }

    /// Raw `.cba` annotation entries for a record, keyed by ply. Empty when
    /// the database ships without a `.cba`, the record has no blob (offset
    /// 0), or the blob is truncated.
    fn cba_entries(&self, idx: usize) -> Vec<(u32, cba::CbaComment)> {
        let Some(cba) = &self.cba else {
            return Vec::new();
        };
        let Some(entry) = self.cbh_entries.get(idx) else {
            return Vec::new();
        };
        cba.entries_at(entry.cba_offset())
    }

    /// Annotator display name from the `.cbc` index, if recorded.
    fn annotator_name(&self, idx: usize) -> Option<String> {
        let entry = self.cbh_entries.get(idx)?;
        self.annotators.name(entry.annotator_id())
    }

    /// Replays the mainline to SAN'd [`AnnotatedMove`]s and overlays the
    /// given `.cba` entries. Without entries this produces the same bare
    /// moves the PGN round-trip would, so callers can use it unconditionally.
    fn annotated_mainline(
        &self,
        decoded: &DecodedGame,
        entries: &[(u32, cba::CbaComment)],
    ) -> Result<crate::annotation::AnnotatedGame> {
        let mut board = match decoded.initial_fen.as_deref() {
            Some(fen) => crate::BoardState::new(Some(fen))?,
            None => crate::BoardState::new(None)?,
        };
        let mut moves = Vec::with_capacity(decoded.moves.len());
        let mut movers = Vec::with_capacity(decoded.moves.len());
        for uci in &decoded.moves {
            // The mover color before the move drives side-dependent NAGs
            // (e.g. byte 0x16 → $22 for White, $23 for Black).
            movers.push(board.turn_color());
            let san = board.san_for_uci(uci)?;
            board.apply_uci(uci)?;
            moves.push(crate::annotation::AnnotatedMove {
                san,
                uci: uci.clone(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            });
        }
        let mut initial_comment = None;
        attach_cba_annotations(
            &mut moves,
            &mut initial_comment,
            &decoded.mainline_plies,
            &movers,
            entries,
        );
        Ok(crate::annotation::AnnotatedGame {
            initial_comment,
            initial_tags: Vec::new(),
            moves,
        })
    }

    /// Resolves display tags for record `idx`.
    pub fn tags_for(&self, idx: usize) -> Option<crate::types::GameTags> {
        let entry = self.cbh_entries.get(idx)?;
        if !entry.is_game() || entry.is_deleted() {
            return None;
        }
        let white = self.players.name(entry.white_id());
        let black = self.players.name(entry.black_id());
        let event = self.tournaments.name(entry.tournament_id());
        let site = self.tournaments.place(entry.tournament_id());
        // The per-game date wins; the tournament date fills the gaps.
        let date = entry.date().or(self.tournaments.date(entry.tournament_id()));
        let round = entry.round().filter(|r| *r != 0).map(|r| r.to_string());
        let result = entry.result();
        Some(crate::types::GameTags {
            white,
            black,
            white_elo: entry.white_elo(),
            black_elo: entry.black_elo(),
            event: event.map(str::to_string),
            site: site.map(str::to_string),
            date,
            round,
            result,
        })
    }

    /// The start date and format from the record's tournament entry.
    pub(crate) fn tournament_details(
        &self,
        idx: usize,
    ) -> (Option<String>, Option<crate::crosstable::TournamentFormat>) {
        let Some(entry) = self.cbh_entries.get(idx) else {
            return (None, None);
        };
        let id = entry.tournament_id();
        let start = self
            .tournaments
            .date(id)
            .filter(|date| date.year.is_some() && date.month.is_some() && date.day.is_some());
        (start.map(|date| date.to_pgn_string()), self.tournaments.format(id))
    }

    /// The teams the players of record `idx` played for.
    pub(crate) fn teams_of(&self, idx: usize) -> [Option<&str>; 2] {
        self.teams.of_game(idx)
    }

    /// The round of record `idx` as in a PGN tag: `5`, or `5.3` with the
    /// board of a team match or the game of a longer match.
    pub(crate) fn full_round(&self, idx: usize) -> Option<String> {
        let entry = self.cbh_entries.get(idx)?;
        match (entry.round(), entry.subround()) {
            (round, None) => round.map(|round| round.to_string()),
            (Some(round), Some(sub)) => Some(format!("{round}.{sub}")),
            (None, Some(sub)) => Some(format!("?.{sub}")),
        }
    }

    /// The move count the listing shows (see [`Self::listed_game`]).
    pub(crate) fn stored_moves(&self, idx: usize) -> u32 {
        self.cbh_entries
            .get(idx)
            .and_then(CbhEntry::main_moves)
            .map_or(0, u32::from)
    }

    /// Record ids of the games whose tournament entry has this name.
    pub(crate) fn games_of_event(&self, event: &str) -> Vec<u32> {
        let mut matches: HashMap<u32, bool> = HashMap::new();
        self.game_indices
            .iter()
            .copied()
            .filter(|&idx| {
                let id = self.cbh_entries[idx as usize].tournament_id();
                *matches
                    .entry(id)
                    .or_insert_with(|| self.tournaments.name(id) == Some(event))
            })
            .collect()
    }

    pub fn listed_game(&self, idx: usize) -> Option<crate::types::CbhListedGame> {
        let entry = self.cbh_entries.get(idx)?;
        if !entry.is_game() || entry.is_deleted() {
            return None;
        }
        let tags = self.tags_for(idx)?;
        // Byte 45 of the record stores the mainline length (255 = unknown);
        // no CBG decode needed for listings.
        let moves = entry.main_moves().unwrap_or(0);
        Some(crate::types::ListedGame {
            id: crate::types::CbhGameId(idx as u32),
            white: tags.white,
            black: tags.black,
            white_elo: tags.white_elo,
            black_elo: tags.black_elo,
            event: tags.event,
            site: tags.site,
            date: tags.date,
            round: tags.round,
            result: tags.result,
            moves,
            deleted: false,
            opening: entry.opening(),
        })
    }
}

// ---------------------------------------------------------------------------
// CBA overlay

/// Applies `.cba` entries to a SAN-walked mainline.
///
/// `plies` and `movers` parallel `moves`. Entries whose ply is not a
/// mainline ply are dropped — that covers game-level markers (ply
/// `0xFF FF FF`), annotations inside variations (which this crate does not
/// materialize), and plies past the decoded mainline. Text placement
/// follows PGN conventions so the result round-trips through the PGN
/// parser: text *after* a move becomes that move's comment, text *before*
/// a move becomes the previous mainline move's comment (the game's initial
/// comment for ply 0). Multiple prose blocks on one target merge with
/// newlines; for multi-language variants the default-language (0) entry
/// wins. Squares and arrows become `%csl`/`%cal` comment tags in the
/// Lichess token format the GUI already renders (`Gd4`, `Rd2De4`).
fn attach_cba_annotations(
    moves: &mut [crate::annotation::AnnotatedMove],
    initial_comment: &mut Option<String>,
    plies: &[u32],
    movers: &[Color],
    entries: &[(u32, cba::CbaComment)],
) {
    let mut by_ply: HashMap<u32, Vec<&cba::CbaComment>> = HashMap::new();
    for (ply, comment) in entries {
        by_ply.entry(*ply).or_default().push(comment);
    }
    for i in 0..moves.len() {
        let Some(list) = by_ply.get(&plies[i]) else {
            continue;
        };
        let mover = movers[i];
        let mut nags: Vec<u8> = Vec::new();
        // (lang, text) — replaced by a lang-0 entry when one follows.
        let mut after: Option<(u16, String)> = None;
        let mut before: Option<(u16, String)> = None;
        let mut circles: Vec<String> = Vec::new();
        let mut arrows: Vec<String> = Vec::new();
        for comment in list {
            match comment {
                cba::CbaComment::Symbol {
                    symbol,
                    evaluation,
                    prefix,
                } => {
                    if let Some(nag) = symbol.and_then(|b| cba::symbol_nag(b, mover)) {
                        nags.push(nag);
                    }
                    if let Some(nag) = evaluation.and_then(|b| cba::evaluation_nag(b, mover)) {
                        nags.push(nag);
                    }
                    if let Some(nag) = prefix.and_then(cba::prefix_nag) {
                        nags.push(nag);
                    }
                }
                cba::CbaComment::TextAfter { lang, text } => {
                    if after.as_ref().is_none_or(|(l, _)| *l != 0) {
                        after = Some((*lang, text.clone()));
                    }
                }
                cba::CbaComment::TextBefore { lang, text } => {
                    if before.as_ref().is_none_or(|(l, _)| *l != 0) {
                        before = Some((*lang, text.clone()));
                    }
                }
                cba::CbaComment::Squares(squares) => {
                    circles.extend(squares.iter().map(|(c, sq)| format!("{c}{sq}")));
                }
                cba::CbaComment::Arrows(arrow_list) => {
                    arrows.extend(arrow_list.iter().map(|(c, f, t)| format!("{c}{f}{t}")));
                }
            }
        }
        if !nags.is_empty() {
            moves[i].nags.extend(nags);
            moves[i].nags = crate::annotation::normalize_nags(std::mem::take(&mut moves[i].nags));
        }
        if let Some((_, text)) = after {
            merge_comment(&mut moves[i].comment, text);
        }
        if !circles.is_empty() {
            moves[i]
                .tags
                .push(crate::annotation::CommentTag::new("%csl", circles.join(",")));
        }
        if !arrows.is_empty() {
            moves[i]
                .tags
                .push(crate::annotation::CommentTag::new("%cal", arrows.join(",")));
        }
        if let Some((_, text)) = before {
            if i == 0 {
                merge_comment(initial_comment, text);
            } else {
                merge_comment(&mut moves[i - 1].comment, text);
            }
        }
    }
}

/// Appends `text` to a comment slot, joining multiple prose blocks with a
/// newline.
fn merge_comment(slot: &mut Option<String>, text: String) {
    match slot {
        Some(existing) => {
            existing.push('\n');
            existing.push_str(&text);
        }
        None => *slot = Some(text),
    }
}

// ---------------------------------------------------------------------------
// Capability traits — strict `GameId` delegates.

impl crate::db_traits::sealed::Sealed for ClassicDb {}

impl ClassicDb {
    /// Converts one game to canonical PGN text (tags + replayed movetext).
    /// Chess960-flagged games additionally carry `Variant "Chess960"`
    /// next to the FEN/SetUp tags; `.cba` annotations surface as NAGs,
    /// comments and `%csl`/`%cal` drawing tags, and the annotator name as
    /// an `Annotator` tag.
    pub fn game_pgn_text(&self, id: u32) -> crate::Result<String> {
        let idx = id as usize;
        let tags = self.tags_for(idx).ok_or_else(|| {
            crate::ChessBrowserError::Other(format!("Game {id} not found"))
        })?;
        let decoded = self.decoded_moves(idx)?;
        let initial_fen = decoded
            .initial_fen
            .clone()
            .unwrap_or_else(|| STANDARD_START_FEN.to_string());
        let annotated = self.annotated_mainline(&decoded, &self.cba_entries(idx))?;
        // Chess960 games carry a Variant tag next to FEN/SetUp for PGN
        // interoperability; the importer ignores unknown tags, and standard
        // games are unaffected.
        let mut raw_tags = if decoded.is_chess960 {
            vec![("Variant".to_string(), "Chess960".to_string())]
        } else {
            Vec::new()
        };
        if let Some(annotator) = self.annotator_name(idx) {
            raw_tags.push(("Annotator".to_string(), annotator));
        }
        crate::serialize_buffer_to_pgn(
            &raw_tags,
            &tags,
            &initial_fen,
            annotated.initial_comment.as_deref(),
            &annotated,
        )
    }

    /// Identity hashes for the given game ids, decoded straight from CBG.
    /// Unlike [`Self::game_pgn_text`] this skips PGN serialization and SAN
    /// generation entirely; the FEN is still normalized through the board so
    /// the hashes match what the PGN ingest computes for the same games.
    /// Returns the hashes (deduplicated) plus how many ids could not be
    /// decoded (guiding text, undecodable records, missing tags).
    pub fn identity_hashes(&self, ids: &[u32]) -> (HashSet<u64>, usize) {
        let mut hashes = HashSet::with_capacity(ids.len());
        let mut skipped = 0usize;
        for &id in ids {
            match self.identity_hash(id) {
                Some(hash) => {
                    hashes.insert(hash);
                }
                None => skipped += 1,
            }
        }
        (hashes, skipped)
    }

    fn identity_hash(&self, id: u32) -> Option<u64> {
        let idx = id as usize;
        let tags = self.tags_for(idx)?;
        let decoded = self.decoded_moves(idx).ok()?;
        let board = match decoded.initial_fen.as_deref() {
            Some(fen) => crate::BoardState::new(Some(fen)).ok()?,
            None => crate::BoardState::new(None).ok()?,
        };
        Some(crate::pgn::game_identity_from_ucis(
            &board.fen(),
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &decoded.moves,
        ))
    }

    /// Converts one game directly into the ingest representation, skipping
    /// the PGN text round-trip (serialize + re-parse + SAN walk). Every field
    /// matches what ingesting the equivalent PGN text produces:
    ///
    /// - the start FEN is normalized through the board exactly like the PGN
    ///   parser's `begin_movetext` (the serializer only emits a FEN tag for
    ///   non-standard positions, and both paths parse it back through
    ///   `BoardState::new(...).fen()`),
    /// - the identity hash feeds the same normalized FEN / players / year /
    ///   UCI moves as the collector's `game_identity`,
    /// - the Chess960 variant tag matches the serializer's output,
    /// - `.cba` annotations produce the same `annotations` payload the PGN
    ///   parser builds from the equivalent text (and games without any
    ///   entries keep `annotations: None`), and
    /// - the clock tag takes the value the empty CBH conversion always
    ///   produces (`"clkc"`), while the game outcome rides `tags.result`
    ///   exactly as the serializer's result terminator round-trips.
    pub(crate) fn game_to_ingest(&self, id: u32) -> crate::Result<crate::pgn::GameWithMoves> {
        let idx = id as usize;
        let tags = self.tags_for(idx).ok_or_else(|| {
            crate::ChessBrowserError::Other(format!("Game {id} not found"))
        })?;
        let decoded = self.decoded_moves(idx)?;
        let cba_entries = self.cba_entries(idx);
        let annotations = if cba_entries.is_empty() {
            None
        } else {
            Some(self.annotated_mainline(&decoded, &cba_entries)?)
        };
        let mut board = match decoded.initial_fen.as_deref() {
            Some(fen) => crate::BoardState::new(Some(fen))?,
            None => crate::BoardState::new(None)?,
        };
        let initial_fen = board.fen();
        let initial_hash = board.hash();
        let initial_piece_keys = board.piece_keys();
        let mut moves = Vec::with_capacity(decoded.moves.len());
        let mut positions = Vec::with_capacity(decoded.moves.len());
        for uci in &decoded.moves {
            board.apply_uci(uci)?;
            moves.push(crate::pgn::GameMove { uci: uci.clone() });
            positions.push((board.hash(), board.piece_keys()));
        }
        let identity_hash = crate::pgn::game_identity_from_ucis(
            &initial_fen,
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &decoded.moves,
        );
        let mut raw_tags = if decoded.is_chess960 {
            vec![("Variant".to_string(), "Chess960".to_string())]
        } else {
            Vec::new()
        };
        if let Some(annotator) = self.annotator_name(idx) {
            raw_tags.push(("Annotator".to_string(), annotator));
        }
        let outcome = tags.result;
        Ok(crate::pgn::GameWithMoves {
            moves,
            initial_fen,
            tags,
            raw_tags,
            outcome,
            annotations,
            clock_tag: "clkc".to_string(),
            identity_hash,
            replay: crate::pgn::ReplayData {
                initial_hash,
                initial_piece_keys,
                positions,
            },
        })
    }
}

impl crate::db_traits::GameSource for ClassicDb {
    type Id = crate::types::CbhGameId;

    fn game_count(&self) -> crate::Result<u64> {
        Ok(self.num_games() as u64)
    }

    fn load_game_view(&self, id: Self::Id) -> crate::Result<crate::GameViewData> {
        let idx = id.0 as usize;
        let tags = self.tags_for(idx).ok_or_else(|| {
            crate::ChessBrowserError::Other(format!("Game {} not found", id.0))
        })?;
        let decoded = self.decoded_moves(idx)?;
        let annotated = self.annotated_mainline(&decoded, &self.cba_entries(idx))?;
        let annotations = (!annotated.is_empty()).then_some(annotated);
        let initial_fen = decoded
            .initial_fen
            .unwrap_or_else(|| STANDARD_START_FEN.to_string());
        crate::build_game_view(id.0, initial_fen, &decoded.moves, annotations.as_ref(), &tags, None)
    }
}

impl crate::db_traits::CbhQueryable for ClassicDb {
    type Id = crate::types::CbhGameId;

    fn cbh_page_games(
        &self,
        query: &crate::types::MetadataQuery,
        params: crate::types::ListParams<'_>,
    ) -> (u64, Vec<crate::types::CbhListedGame>) {
        self.page_games(query, params)
    }

    fn cbh_list_players(&self) -> Vec<crate::types::PlayerEntry> {
        // Mirrors chessbase.rs command aggregation; kept here for trait completeness.
        use std::collections::HashMap;
        let mut map: HashMap<String, u32> = HashMap::new();
        for &idx in self.game_indices() {
            if let Some(g) = self.listed_game(idx as usize) {
                if let Some(w) = g.white { *map.entry(w).or_insert(0) += 1; }
                if let Some(b) = g.black { *map.entry(b).or_insert(0) += 1; }
            }
        }
        let mut v: Vec<_> = map.into_iter().map(|(name, games)| crate::types::PlayerEntry { name, games }).collect();
        v.sort_by(|a, b| b.games.cmp(&a.games).then(a.name.cmp(&b.name)));
        v
    }

    fn cbh_list_events(&self) -> Vec<crate::types::EventEntry> {
        use std::collections::HashMap;
        let mut map: HashMap<String, (u32, Option<u16>, Option<u16>)> = HashMap::new();
        for &idx in self.game_indices() {
            if let Some(g) = self.listed_game(idx as usize)
                && let Some(ev) = g.event
            {
                let e = map.entry(ev).or_insert((0, None, None));
                e.0 += 1;
                if let Some(d) = g.date.and_then(|d| d.year) {
                    e.1 = Some(e.1.map(|y| y.min(d)).unwrap_or(d));
                    e.2 = Some(e.2.map(|y| y.max(d)).unwrap_or(d));
                }
            }
        }
        let mut v: Vec<_> = map.into_iter().map(|(name, (games, yf, yt))| crate::types::EventEntry { name, games, year_from: yf, year_to: yt }).collect();
        v.sort_by(|a, b| b.games.cmp(&a.games).then(a.name.cmp(&b.name)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic whole-DB fixture: 4 CBH records (game, guiding text,
    /// deleted game, game) with two empty CBG blobs.
    ///
    /// Regression test for whole-database transfers resolving dense
    /// `0..num_games` ordinals instead of CBH record indices: ordinal 1 is
    /// a guiding-text record, so the ordinal mapping decodes a non-game
    /// (and shifts every later id), while the record mapping `[0, 3]`
    /// decodes both games.
    fn sparse_fixture_stem(tag: &str) -> PathBuf {
        use std::time::{SystemTime, UNIX_EPOCH};
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("chess-browser-cbh-{tag}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let stem = dir.join("sparse");
        // .cbh: 46-byte header + 4 records of 46 bytes. games_plus_one at
        // bytes 6..10 is informational only (read_cbh is permissive).
        let mut cbh = vec![0u8; CBH_HEADER_SIZE];
        cbh[6..10].copy_from_slice(&5u32.to_be_bytes());
        let mut record = |flags: u8, cbg_offset: u32| {
            let mut raw = [0u8; CBH_ENTRY_SIZE];
            raw[0] = flags;
            raw[1..5].copy_from_slice(&cbg_offset.to_be_bytes());
            cbh.extend_from_slice(&raw);
        };
        record(0x01, 26); // game -> first blob
        record(0x02, 0); // guiding text (not a game)
        record(0x81, 0); // game + deleted
        record(0x01, 30); // game -> second blob
        std::fs::write(stem.with_extension("cbh"), &cbh).expect("write .cbh");
        // .cbg: 26-byte header + two empty game blobs (size 4 = header
        // only, zero moves) at offsets 26 and 30.
        let mut cbg = vec![0u8; cbg::CBG_HEADER_SIZE];
        cbg.extend_from_slice(&4u32.to_be_bytes());
        cbg.extend_from_slice(&4u32.to_be_bytes());
        std::fs::write(stem.with_extension("cbg"), &cbg).expect("write .cbg");
        stem
    }

    #[test]
    fn sparse_db_uses_record_indices_not_ordinals() {
        let stem = sparse_fixture_stem("indices");
        let db = ClassicDb::open(&stem).expect("open fixture");
        assert_eq!(db.total_records(), 4);
        assert_eq!(db.num_games(), 2);
        assert_eq!(db.game_indices(), &[0, 3]);
        // The dense ordinal mapping `0..num_games` would be `[0, 1]`;
        // record 1 is guiding text, so it must never be treated as a game.
        assert_ne!(db.game_indices(), &[0, 1]);
        assert!(db.decoded_moves(0).expect("game 0").moves.is_empty());
        assert!(db.decoded_moves(1).is_err(), "guiding text is not a game");
        assert!(db.decoded_moves(2).is_err(), "deleted game is not listed");
        assert!(db.decoded_moves(3).expect("game 3").moves.is_empty());
        assert!(db.listed_game(0).expect("listed 0").id.0 == 0);
        assert!(db.listed_game(1).is_none());
        assert!(db.listed_game(3).expect("listed 3").id.0 == 3);
        // The enum-level accessor used by whole-database transfers.
        let outer = crate::chessbase::ChessbaseDb::open(&stem).expect("open outer");
        assert_eq!(outer.num_games(), 2);
        assert_eq!(outer.all_game_ids(), vec![0, 3]);
    }

    /// Two teams of two players that met in two rounds.
    #[test]
    fn team_matches_have_crosstables() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("match");
        let mut cbh = vec![0u8; CBH_HEADER_SIZE];
        // White, Black, result (2 = 1-0, 1 = draw), round, board. Players
        // 0 and 1 are from Porz, 2 and 3 from Solingen.
        for [white, black, result, round, board] in [
            [0, 2, 2, 1, 1],
            [3, 1, 1, 1, 2],
            [2, 0, 1, 2, 1],
            [1, 3, 2, 2, 2],
        ] {
            let mut raw = [0u8; CBH_ENTRY_SIZE];
            raw[0] = 0x01;
            raw[4] = 26;
            (raw[11], raw[14], raw[27]) = (white, black, result);
            (raw[29], raw[30], raw[45]) = (round, board, 30);
            cbh.extend_from_slice(&raw);
        }
        std::fs::write(stem.with_extension("cbh"), &cbh).unwrap();
        let mut cbg = vec![0u8; cbg::CBG_HEADER_SIZE];
        cbg.extend_from_slice(&4u32.to_be_bytes());
        std::fs::write(stem.with_extension("cbg"), &cbg).unwrap();
        let names = |extension: &str, size: usize, names: &[&str]| {
            let mut data = vec![0u8; 28];
            data[0] = names.len() as u8;
            for name in names {
                let start = data.len() + 9;
                data.resize(data.len() + size, 0);
                data[start..start + name.len()].copy_from_slice(name.as_bytes());
            }
            std::fs::write(stem.with_extension(extension), data).unwrap();
        };
        names("cbp", cbp::CBP_RECORD_SIZE, &["Adams", "Brown", "Clark", "Davis"]);
        names("cbt", cbt::CBT_RECORD_SIZE, &["Porz-Solingen"]);
        cbe::tests::write_teams(
            &stem,
            &[(b"Porz", 0), (b"Solingen", 2)],
            &[[0, 1], [1, 0], [1, 0], [0, 1]],
        );

        let db = crate::chessbase::ChessbaseDb::open(&stem).unwrap();
        let table = crate::crosstable::crosstable(&db, 1).unwrap();
        assert!(!table.teams_missing);
        let teams = table.team_table.unwrap();
        let standings: Vec<_> = teams
            .teams
            .iter()
            .map(|team| (team.name.as_str(), team.match_points, team.board_points))
            .collect();
        assert_eq!(standings, [("Porz", 4, 3.0), ("Solingen 2", 0, 1.0)]);
        // Each match lists its games by board.
        let games: Vec<_> = teams
            .matches
            .iter()
            .map(|m| {
                let ids = m.encounter.games.iter();
                ids.map(|&game| table.games[game as usize].id).collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(games, [[0, 1], [2, 3]]);
        // The game list keeps showing the plain round.
        let classic = ClassicDb::open(&stem).unwrap();
        assert_eq!(classic.listed_game(1).unwrap().round.as_deref(), Some("1"));
    }

    /// The semantic table must assign every index except the documented
    /// unused block 0xED-0xFD.
    #[test]
    fn semantic_table_is_complete() {
        let table = super::cbg::sem_table();
        let unused: Vec<u8> = (0u8..=255)
            .filter(|v| table[*v as usize] == super::cbg::Sem::Unused)
            .collect();
        assert_eq!(unused, (0xEDu8..=0xFD).collect::<Vec<_>>());

        // No index may be left unassigned (everything except the unused
        // block must carry a real semantic).
        let assigned: Vec<u8> = (0u8..=255)
            .filter(|v| table[*v as usize] != super::cbg::Sem::Unused)
            .collect();
        assert_eq!(assigned.len(), 239, "assigned count");
    }

    /// Synthetic end-to-end fixture: a tiny CBG blob encoding
    /// 1. e4 c5 2. Nf3 (mainline) with a variation 2...d6 3. d4 inserted.
    ///
    /// Exercises count handling across push/pop without any real files. The
    /// variation is decoded but not emitted; the pop then restores the
    /// mainline, and the final pop at depth 0 is a no-op segment marker.
    #[test]
    fn synthetic_variation_counts_globally() {
        use super::cbg::{PawnKind, Sem, MOVE_NUMBER_LOOKUP};
        let table = super::cbg::sem_table();
        // Semantic index of a semantic, and the encoder's cipher value for
        // it (the position whose lookup output is that index).
        let code = |sem: Sem| -> u8 {
            (0u8..=255)
                .find(|v| table[*v as usize] == sem)
                .expect("semantic present")
        };
        let cipher = |sem: Sem| -> u8 {
            let idx = code(sem);
            (0u8..=255)
                .find(|v| MOVE_NUMBER_LOOKUP[*v as usize] == idx)
                .expect("lookup is a permutation")
        };
        // Translated stream: moves and specials. Encoding applies
        // stored = value + count (count = moves so far, specials excluded).
        let sems = [
            Sem::Pawn(4, PawnKind::Double), // 1. e4    (count 0)
            Sem::Pawn(2, PawnKind::Double), // 1... c5  (count 1)
            Sem::Piece(3, 1, 7, 2),         // 2. Nf3   (count 2, second knight)
            Sem::Push,                      //          (no count)
            Sem::Pawn(3, PawnKind::Single), // (var) 2... d6 (count 3)
            Sem::Pop,
            Sem::Pop, // terminator
        ];
        let mut blob: Vec<u8> = Vec::new();
        let mut count = 0u8;
        for s in sems {
            // Specials (push/pop) are also stored under the count cipher but
            // do not advance the counter; the final pop terminates the data.
            blob.push(cipher(s).wrapping_add(count));
            if !matches!(s, Sem::Push | Sem::Pop) {
                count = count.wrapping_add(1);
            }
        }
        // CBG blob: u32 BE size (incl. itself), no setup, then the stream.
        let size = (4 + blob.len()) as u32;
        let mut data = Vec::new();
        data.extend_from_slice(&size.to_be_bytes());
        data.extend_from_slice(&blob);

        let game = super::cbg::decode_blob_for_tests(&data[4..]).unwrap();
        assert_eq!(game.moves, vec!["e2e4", "c7c5", "g1f3"]);
    }

    /// Builds a synthetic 36-byte Chess960 setup blob for the given back
    /// ranks (white files a..h, black files a..h; white to move, all
    /// castling, move 1), MSB-first bit order per the format's `readbit`.
    fn synthetic_960_setup_blob(white_backrank: [char; 8], black_backrank: [char; 8]) -> Vec<u8> {
        let mut bits: Vec<bool> = Vec::new();
        let push_bits = |value: u32, count: usize, bits: &mut Vec<bool>| {
            for k in (0..count).rev() {
                bits.push((value >> k) & 1 == 1);
            }
        };
        // Header: 11 reserved, side to move (white = 0), 4-bit en-passant
        // file (0), 4 reserved, castling wings (all four set), move number.
        push_bits(0, 12, &mut bits);
        push_bits(0, 4, &mut bits);
        push_bits(0, 4, &mut bits);
        push_bits(0b1111, 4, &mut bits);
        push_bits(1, 8, &mut bits);
        // Piece codes per parse_960_setup; column-major scan (a1,a2,…,b1,…):
        // per file — backrank piece, pawn, four empties, pawn, backrank piece.
        let code = |ch: char| -> u32 {
            match ch {
                'K' => 1,
                'Q' => 2,
                'N' => 3,
                'B' => 4,
                'R' => 5,
                'P' => 6,
                'k' => 9,
                'q' => 10,
                'n' => 11,
                'b' => 12,
                'r' => 13,
                'p' => 14,
                _ => unreachable!(),
            }
        };
        let backrank = white_backrank;
        for file in 0..8 {
            for ch in [
                backrank[file],
                'P',
                '.',
                '.',
                '.',
                '.',
                'p',
                black_backrank[file],
            ] {
                if ch == '.' {
                    bits.push(false);
                } else {
                    bits.push(true);
                    push_bits(code(ch), 4, &mut bits);
                }
            }
        }
        while bits.len() < 36 * 8 {
            bits.push(false);
        }
        bits.chunks(8)
            .map(|chunk| {
                chunk.iter().enumerate().fold(
                    0u8,
                    |byte, (i, bit)| if *bit { byte | (1 << (7 - i)) } else { byte },
                )
            })
            .collect()
    }

    /// Encodes a semantic under the 960 cipher
    /// (`sem = LOOKUP960[raw] - count` → `raw = LOOKUP960⁻¹(sem + count)`).
    fn cipher960(sem: super::cbg::Sem, count: u8) -> u8 {
        use super::cbg::{MOVE_NUMBER_LOOKUP_960, sem_table};
        let table = sem_table();
        let sem_idx = (0u8..=255)
            .find(|v| table[*v as usize] == sem)
            .expect("semantic present");
        let target = sem_idx.wrapping_add(count);
        (0u8..=255)
            .find(|v| MOVE_NUMBER_LOOKUP_960[*v as usize] == target)
            .expect("960 lookup is a permutation")
    }

    /// Synthetic end-to-end fixture: a 960-flagged CBG blob with a 36-byte
    /// setup encoding the standard start position and a 960-cipher move
    /// stream (`1. e4 e5`). Exercises the 960 setup bitstream (1 occupancy
    /// bit + 4-bit codes), the 960 lookup table with count-subtracted-after
    /// translation, and the `is_chess960` flag — independent of any
    /// mounted database.
    #[test]
    fn synthetic_chess960_blob_decodes() {
        use super::cbg::{PawnKind, Sem};

        // Mega record 3651221's placement (Svidler–Aronian, game 2).
        let mut blob = synthetic_960_setup_blob(
            ['B', 'Q', 'N', 'R', 'K', 'B', 'R', 'N'],
            ['b', 'q', 'n', 'r', 'k', 'b', 'r', 'n'],
        );
        blob.push(cipher960(Sem::Pawn(4, PawnKind::Double), 0));
        blob.push(cipher960(Sem::Pawn(4, PawnKind::Double), 1));
        blob.push(cipher960(Sem::Pop, 2)); // pop terminator

        // Wrap as a CBG blob: flags byte 0x4a (setup + Chess960), 3-byte size.
        let size = (4 + blob.len()) as u32;
        let mut data = vec![0x4a];
        data.extend_from_slice(&size.to_be_bytes()[1..4]);
        data.extend_from_slice(&blob);

        let game = super::cbg::decode_960_blob_for_tests(&data).unwrap();
        assert!(game.is_chess960);
        assert_eq!(
            game.initial_fen.as_deref(),
            Some("bqnrkbrn/pppppppp/8/8/8/8/PPPPPPPP/BQNRKBRN w KQkq - 0 1")
        );
        assert_eq!(game.moves, vec!["e2e4", "e7e5"]);
    }

    /// Full-chain fixture: a one-game synthetic CBH database whose game is
    /// 960-flagged. `game_pgn_text` must export it with `Variant
    /// "Chess960"` next to FEN/SetUp and the replayed movetext.
    #[test]
    fn synthetic_chess960_db_exports_pgn_with_variant_tag() {
        use super::cbg::{PawnKind, Sem};
        use std::time::{SystemTime, UNIX_EPOCH};

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("chess-browser-cbh-960-{suffix}"));
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let stem = dir.join("nine60");

        let mut blob = synthetic_960_setup_blob(
            ['B', 'Q', 'N', 'R', 'K', 'B', 'R', 'N'],
            ['b', 'q', 'n', 'r', 'k', 'b', 'r', 'n'],
        );
        blob.push(cipher960(Sem::Pawn(4, PawnKind::Double), 0));
        blob.push(cipher960(Sem::Pawn(4, PawnKind::Double), 1));
        blob.push(cipher960(Sem::Pop, 2)); // pop terminator

        let mut cbh = vec![0u8; CBH_HEADER_SIZE];
        cbh[6..10].copy_from_slice(&2u32.to_be_bytes());
        let mut record = [0u8; CBH_ENTRY_SIZE];
        record[0] = 0x01; // game
        record[1..5].copy_from_slice(&26u32.to_be_bytes()); // cbg offset
        cbh.extend_from_slice(&record);
        std::fs::write(stem.with_extension("cbh"), &cbh).expect("write .cbh");
        // CBG: 26-byte file header + blob (flags 0x4a: setup + Chess960).
        let size = (4 + blob.len()) as u32;
        let mut cbg_file = vec![0u8; super::cbg::CBG_HEADER_SIZE];
        cbg_file.push(0x4a);
        cbg_file.extend_from_slice(&size.to_be_bytes()[1..4]);
        cbg_file.extend_from_slice(&blob);
        std::fs::write(stem.with_extension("cbg"), &cbg_file).expect("write .cbg");

        let db = ClassicDb::open(&stem).expect("open fixture");
        let pgn = db.game_pgn_text(0).expect("export");
        assert!(pgn.contains("[Variant \"Chess960\"]"), "{pgn}");
        assert!(
            pgn.contains("[FEN \"bqnrkbrn/pppppppp/8/8/8/8/PPPPPPPP/BQNRKBRN w KQkq - 0 1\"]"),
            "{pgn}"
        );
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        assert!(pgn.contains("1. e4 e5"), "{pgn}");
    }

    /// Synthetic CBH database with real metadata and moves: two games
    /// (standard start with players/elos/date/round/result, and a 960
    /// setup game), one player pair in a CBP index. Shared by the
    /// direct-ingest parity and equivalence tests.
    fn parity_fixture_stem(tag: &str) -> PathBuf {
        use super::cbg::{PawnKind, Sem, MOVE_NUMBER_LOOKUP};
        use std::time::{SystemTime, UNIX_EPOCH};

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("chess-browser-cbh-parity-{tag}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let stem = dir.join("parity");

        let table = super::cbg::sem_table();
        let code = |sem: Sem| -> u8 {
            (0u8..=255)
                .find(|v| table[*v as usize] == sem)
                .expect("semantic present")
        };
        let cipher = |sem: Sem, count: u8| -> u8 {
            let idx = code(sem);
            (0u8..=255)
                .find(|v| MOVE_NUMBER_LOOKUP[*v as usize] == idx)
                .expect("lookup is a permutation")
                .wrapping_add(count)
        };

        // Game 1 stream: 1. e4 c5 2. Nf3 (count advances per move).
        let stream1 = [
            cipher(Sem::Pawn(4, PawnKind::Double), 0),
            cipher(Sem::Pawn(2, PawnKind::Double), 1),
            cipher(Sem::Piece(3, 1, 7, 2), 2),
            cipher(Sem::Pop, 3),
        ];
        // Game 2 stream: 960 setup + 1. e4 e5.
        let mut setup2 = synthetic_960_setup_blob(
            ['B', 'Q', 'N', 'R', 'K', 'B', 'R', 'N'],
            ['b', 'q', 'n', 'r', 'k', 'b', 'r', 'n'],
        );
        setup2.push(cipher960(Sem::Pawn(4, PawnKind::Double), 0));
        setup2.push(cipher960(Sem::Pawn(4, PawnKind::Double), 1));
        setup2.push(cipher960(Sem::Pop, 2));

        // CBG file: header, then blob 1 (flags 0x00: no setup) and blob 2
        // (flags 0x4a: setup + Chess960) back to back.
        let mut cbg_file = vec![0u8; super::cbg::CBG_HEADER_SIZE];
        let blob1_len = 4 + stream1.len();
        cbg_file.extend_from_slice(&(blob1_len as u32).to_be_bytes());
        cbg_file.extend_from_slice(&stream1);
        let blob2_len = 4 + setup2.len();
        cbg_file.push(0x4a);
        cbg_file.extend_from_slice(&(blob2_len as u32).to_be_bytes()[1..4]);
        cbg_file.extend_from_slice(&setup2);
        std::fs::write(stem.with_extension("cbg"), &cbg_file).expect("write .cbg");

        // CBH: header + two records with full tag fields.
        let date = |day: u32, month: u32, year: u32| -> [u8; 3] {
            let raw = day | (month << 5) | (year << 9);
            [(raw >> 16) as u8, (raw >> 8) as u8, raw as u8]
        };
        let mut cbh = vec![0u8; CBH_HEADER_SIZE];
        cbh[6..10].copy_from_slice(&3u32.to_be_bytes());
        let mut record0 = [0u8; CBH_ENTRY_SIZE];
        record0[0] = 0x01; // game
        record0[1..5].copy_from_slice(&26u32.to_be_bytes());
        record0[9..12].copy_from_slice(&[0, 0, 0]); // white id 0
        record0[12..15].copy_from_slice(&[0, 0, 1]); // black id 1
        record0[24..27].copy_from_slice(&date(10, 11, 1984));
        record0[27] = 2; // 1-0
        record0[31..33].copy_from_slice(&2715u16.to_be_bytes());
        record0[33..35].copy_from_slice(&2700u16.to_be_bytes());
        cbh.extend_from_slice(&record0);
        let mut record1 = [0u8; CBH_ENTRY_SIZE];
        record1[0] = 0x01; // game
        record1[1..5].copy_from_slice(&((26 + blob1_len) as u32).to_be_bytes());
        record1[9..12].copy_from_slice(&[0, 0, 0]);
        record1[12..15].copy_from_slice(&[0, 0, 1]);
        record1[24..27].copy_from_slice(&date(3, 6, 2006));
        record1[27] = 1; // draw
        record1[31..33].copy_from_slice(&2809u16.to_be_bytes());
        record1[33..35].copy_from_slice(&2772u16.to_be_bytes());
        cbh.extend_from_slice(&record1);
        std::fs::write(stem.with_extension("cbh"), &cbh).expect("write .cbh");

        // CBP: header (count LE) + two 67-byte player records; last name at
        // byte 9, first name at byte 39 (both zero-terminated fields).
        let player = |last: &str, first: &str| -> [u8; 67] {
            let mut rec = [0u8; 67];
            rec[9..9 + last.len()].copy_from_slice(last.as_bytes());
            rec[39..39 + first.len()].copy_from_slice(first.as_bytes());
            rec
        };
        let mut cbp = vec![0u8; 28];
        cbp[0..4].copy_from_slice(&2u32.to_le_bytes());
        cbp.extend_from_slice(&player("Kasparov", "Gary"));
        cbp.extend_from_slice(&player("Karpov", "Anatoly"));
        std::fs::write(stem.with_extension("cbp"), &cbp).expect("write .cbp");
        stem
    }

    /// Direct conversion (`game_to_ingest`) must produce exactly what
    /// ingesting the PGN text round-trip would: identity hash, moves, tags,
    /// raw tags, outcome, clock tag, annotations and replay all match.
    #[test]
    fn game_to_ingest_matches_pgn_round_trip() {
        let stem = parity_fixture_stem("roundtrip");
        let db = ClassicDb::open(&stem).expect("open fixture");
        for id in [0u32, 1] {
            let direct = db.game_to_ingest(id).expect("direct conversion");
            let pgn = db.game_pgn_text(id).expect("pgn text");
            let (mut parsed, errors) =
                crate::pgn::collect_games_bytes(pgn.as_bytes()).expect("parse pgn");
            assert!(errors.is_empty(), "id {id}: {errors:?}");
            assert_eq!(parsed.len(), 1);
            let via_text = parsed.pop().expect("one game");

            assert_eq!(direct.identity_hash, via_text.identity_hash, "id {id}");
            assert_eq!(direct.initial_fen, via_text.initial_fen, "id {id}");
            assert_eq!(direct.tags, via_text.tags, "id {id}");
            // The text path's `raw_tags` additionally carries the standard
            // tags (the parser collects everything); only the custom split
            // is stored, and it must be identical.
            assert_eq!(
                crate::types::split_custom_tags(&direct.raw_tags),
                crate::types::split_custom_tags(&via_text.raw_tags),
                "id {id}"
            );
            assert_eq!(direct.outcome, via_text.outcome, "id {id}");
            assert_eq!(direct.clock_tag, via_text.clock_tag, "id {id}");
            assert!(direct.annotations.is_none(), "id {id}");
            assert!(via_text.annotations.is_none(), "id {id}");
            let direct_ucis: Vec<&str> =
                direct.moves.iter().map(|m| m.uci.as_str()).collect();
            let text_ucis: Vec<&str> = via_text.moves.iter().map(|m| m.uci.as_str()).collect();
            assert_eq!(direct_ucis, text_ucis, "id {id}");
            assert_eq!(
                direct.replay.initial_hash,
                via_text.replay.initial_hash,
                "id {id}"
            );
            assert_eq!(direct.replay.positions, via_text.replay.positions, "id {id}");
        }

        // Sanity on the fixture itself: the direct conversion carries the
        // metadata and moves the fixture encodes.
        let game0 = db.game_to_ingest(0).unwrap();
        assert_eq!(game0.moves.len(), 3);
        assert_eq!(game0.initial_fen, "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
        assert!(game0.raw_tags.is_empty());
        let game1 = db.game_to_ingest(1).unwrap();
        assert_eq!(
            game1.raw_tags,
            vec![("Variant".to_string(), "Chess960".to_string())]
        );
        let game1_ucis: Vec<&str> = game1.moves.iter().map(|m| m.uci.as_str()).collect();
        assert_eq!(game1_ucis, vec!["e2e4", "e7e5"]);
        let _ = std::fs::remove_dir_all(stem.parent().unwrap());
    }

    /// The direct path and the PGN text path must produce identical
    /// databases for the same CBH source: counts, identity hashes and
    /// stored tags.
    #[test]
    fn chessbase_direct_ingest_matches_text_ingest() {
        use crate::testutil::temp_db;
        use crate::types::CbdbGameId;

        let stem = parity_fixture_stem("equivalence");
        let source =
            crate::ChessbaseDb::open(&stem.with_extension("cbh")).expect("open fixture");
        let ids = source.all_game_ids();
        assert_eq!(ids, vec![0, 1]);

        let mut direct_db = crate::Database::create(temp_db()).unwrap();
        let mut session = direct_db.begin_bulk_import(None, None).unwrap();
        let report = session
            .ingest_chessbase_ids(&source, &ids, None, |_| Ok(()))
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        assert_eq!(report.games_added, 2);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(direct_db.game_count().unwrap(), 2);

        let texts: Vec<String> = ids
            .iter()
            .map(|&id| source.game_pgn_text(id).expect("pgn text"))
            .collect();
        let mut text_db = crate::Database::create(temp_db()).unwrap();
        let mut session = text_db.begin_bulk_import(None, None).unwrap();
        let report = session
            .ingest_text_chunk(&texts.join("\n\n"), PathBuf::from("parity"), None, |_| Ok(()))
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        assert_eq!(report.games_added, 2);
        assert_eq!(text_db.game_count().unwrap(), 2);

        let direct_hashes =
            crate::identity_hashes_for_ids(direct_db.path(), &[0, 1]).unwrap();
        let text_hashes =
            crate::identity_hashes_for_ids(text_db.path(), &[0, 1]).unwrap();
        assert_eq!(direct_hashes, text_hashes);
        for id in [0u32, 1] {
            let direct_game = direct_db.get_game(CbdbGameId(id)).unwrap().unwrap();
            let text_game = text_db.get_game(CbdbGameId(id)).unwrap().unwrap();
            assert_eq!(direct_game.tags, text_game.tags, "id {id}");
        }

        direct_db.close().unwrap();
        text_db.close().unwrap();
        let _ = std::fs::remove_dir_all(stem.parent().unwrap());
    }

    // -----------------------------------------------------------------------
    // .cba annotations — libcbh's MIT-licensed Annotation/TestBase fixture
    // (chess_browser_core/tests/fixtures/cbh_annotation), expectations
    // mirrored from its C++ test (test_cbh_codec.cpp AnnotationTest).

    fn annotation_fixture_stem() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cbh_annotation/TestBase")
    }

    /// Games 0 and 2: symbol NAGs (side-dependent zugzwang → $22 on White's
    /// Nc3) and prefix NAGs 140–145.
    #[test]
    fn testbase_symbol_and_prefix_nags() {
        let db = ClassicDb::open(&annotation_fixture_stem()).expect("open fixture");
        assert_eq!(db.num_games(), 4);

        let g0 = db.game_to_ingest(0).unwrap();
        let ann0 = g0.annotations.as_ref().expect("game 0 annotations");
        assert_eq!(ann0.moves.len(), 9);
        let symbols: [&[u8]; 9] = [&[1], &[2], &[5], &[6], &[3], &[4], &[22], &[8], &[]];
        for (mv, want) in ann0.moves.iter().zip(symbols) {
            assert_eq!(mv.nags, want, "game 0: {}", mv.uci);
        }

        let g2 = db.game_to_ingest(2).unwrap();
        let ann2 = g2.annotations.as_ref().expect("game 2 annotations");
        assert_eq!(ann2.moves.len(), 7);
        let prefixes: [&[u8]; 7] = [&[145], &[142], &[143], &[144], &[140], &[141], &[]];
        for (mv, want) in ann2.moves.iter().zip(prefixes) {
            assert_eq!(mv.nags, want, "game 2: {}", mv.uci);
        }
    }

    /// Game 1: evaluation bytes map to standard PGN NAGs with the mover's
    /// color resolving the side-dependent variants (dxc6 → $133, dxe5 →
    /// $136, Nf5 → $33).
    #[test]
    fn testbase_evaluation_nags_are_side_dependent() {
        let db = ClassicDb::open(&annotation_fixture_stem()).unwrap();
        let g = db.game_to_ingest(1).unwrap();
        let ann = g.annotations.as_ref().expect("game 1 annotations");
        assert_eq!(ann.moves.len(), 16);
        let evaluations: [&[u8]; 16] = [
            &[18], &[16], &[14], &[10], &[13], &[15], &[17], &[19], &[44], &[41], &[36], &[133],
            &[136], &[33], &[146], &[],
        ];
        for (mv, want) in ann.moves.iter().zip(evaluations) {
            assert_eq!(mv.nags, want, "game 1: {}", mv.uci);
        }
    }

    /// Game 3: text before move 1 becomes the game's initial comment, text
    /// after a move that move's comment — exactly how the PGN parser would
    /// attach them.
    #[test]
    fn testbase_text_comments() {
        let db = ClassicDb::open(&annotation_fixture_stem()).unwrap();
        let g = db.game_to_ingest(3).unwrap();
        let ann = g.annotations.as_ref().expect("game 3 annotations");
        assert_eq!(ann.moves.len(), 5);
        assert_eq!(
            ann.initial_comment.as_deref(),
            Some("This is a text before move comment")
        );
        assert_eq!(ann.moves[0].comment, None);
        assert_eq!(
            ann.moves[1].comment.as_deref(),
            Some("This is a text after move comment")
        );
        assert_eq!(
            ann.moves[2].comment.as_deref(),
            Some("Dieser Text nach Zug Kommentar ist auf Deutsch")
        );
        assert!(ann.moves[3].comment.is_none());
        assert!(ann.moves[3].nags.is_empty());
    }

    /// Direct conversion and the PGN text round-trip must agree exactly —
    /// annotations, identity hash and the Annotator tag — for all four
    /// fixture games.
    #[test]
    fn testbase_annotations_round_trip_through_pgn() {
        let db = ClassicDb::open(&annotation_fixture_stem()).unwrap();
        for id in [0u32, 1, 2, 3] {
            let direct = db.game_to_ingest(id).unwrap();
            assert!(
                direct
                    .raw_tags
                    .iter()
                    .any(|(k, v)| k == "Annotator" && v == "Test Creator"),
                "id {id}: {:?}",
                direct.raw_tags
            );
            let pgn = db.game_pgn_text(id).unwrap();
            assert!(pgn.contains("[Annotator \"Test Creator\"]"), "id {id}: {pgn}");
            let (mut parsed, errors) =
                crate::pgn::collect_games_bytes(pgn.as_bytes()).expect("parse pgn");
            assert!(errors.is_empty(), "id {id}: {errors:?}");
            assert_eq!(parsed.len(), 1);
            let via_text = parsed.pop().unwrap();
            assert_eq!(direct.annotations, via_text.annotations, "id {id}");
            assert_eq!(direct.identity_hash, via_text.identity_hash, "id {id}");
        }
    }

    /// The game view built straight from the CBH record carries the .cba
    /// initial comment and per-move comment/NAGs.
    #[test]
    fn testbase_game_view_carries_annotations() {
        use crate::db_traits::GameSource;
        let db = ClassicDb::open(&annotation_fixture_stem()).unwrap();
        let view = db.load_game_view(crate::types::CbhGameId(3)).expect("view");
        assert_eq!(
            view.initial_comment.as_deref(),
            Some("This is a text before move comment")
        );
        let c4 = &view.tree.children[0];
        assert_eq!(c4.san, "c4");
        assert!(c4.comment.is_none());
        let e5 = &c4.children[0];
        assert_eq!(e5.san, "e5");
        assert_eq!(
            e5.comment.as_deref(),
            Some("This is a text after move comment")
        );
    }

    /// Entries whose ply is not a mainline ply are dropped: annotations on
    /// variation plies (not materialized) and game-level `0xFF FF FF`
    /// markers never leak onto the wrong move.
    #[test]
    fn cba_entries_off_the_mainline_are_dropped() {
        let bare = || crate::annotation::AnnotatedMove {
            san: String::new(),
            uci: String::new(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        };
        let mut moves = vec![bare(), bare()];
        let plies = [0u32, 1u32]; // mainline; ply 5 belongs to a variation
        let entries = vec![
            (
                0,
                cba::CbaComment::Symbol {
                    symbol: Some(0x01),
                    evaluation: None,
                    prefix: None,
                },
            ),
            (
                5,
                cba::CbaComment::TextAfter {
                    lang: 0,
                    text: "variation comment".into(),
                },
            ),
        ];
        let mut initial = None;
        attach_cba_annotations(
            &mut moves,
            &mut initial,
            &plies,
            &[Color::White, Color::Black],
            &entries,
        );
        assert_eq!(moves[0].nags, vec![1]);
        assert!(moves[1].comment.is_none());
        assert!(initial.is_none());
    }

    /// Text before a later move lands on the previous mainline move's
    /// comment; squares and arrows become `%csl`/`%cal` drawing tags.
    #[test]
    fn cba_text_before_attaches_to_previous_move_and_tags_decode() {
        let bare = || crate::annotation::AnnotatedMove {
            san: String::new(),
            uci: String::new(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        };
        let mut moves = vec![bare(), bare()];
        let plies = [0u32, 1u32];
        let entries = vec![
            (
                1,
                cba::CbaComment::TextBefore {
                    lang: 0,
                    text: "before move two".into(),
                },
            ),
            (
                1,
                cba::CbaComment::TextAfter {
                    lang: 0,
                    text: "after move two".into(),
                },
            ),
            (
                1,
                cba::CbaComment::Squares(vec![('G', "d4".into()), ('R', "f6".into())]),
            ),
            (
                1,
                cba::CbaComment::Arrows(vec![('Y', "e2".into(), "e4".into())]),
            ),
        ];
        let mut initial = None;
        attach_cba_annotations(
            &mut moves,
            &mut initial,
            &plies,
            &[Color::White, Color::Black],
            &entries,
        );
        assert!(initial.is_none());
        // Text before move two merges into move one's comment.
        assert_eq!(moves[0].comment.as_deref(), Some("before move two"));
        // Move two keeps its own after-text plus the drawing tags.
        assert_eq!(moves[1].comment.as_deref(), Some("after move two"));
        assert_eq!(
            moves[1].tags,
            vec![
                crate::annotation::CommentTag::new("%csl", "Gd4,Rf6"),
                crate::annotation::CommentTag::new("%cal", "Ye2e4"),
            ]
        );
    }
}
