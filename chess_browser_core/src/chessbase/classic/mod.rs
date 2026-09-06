//! Classic CBH (ChessBase 6–16) read-only implementation.
//! Moves + metadata only; annotations/multimedia/keys deferred.

mod cbh;
mod cbg;
mod cbp;
mod cbt;
mod page;

pub use cbh::{CbhEntry, CbhHeader, CBH_ENTRY_SIZE, CBH_HEADER_SIZE};
pub use cbg::DecodedGame;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::{ChessBrowserError, Result};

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
        })
    }
}

// ---------------------------------------------------------------------------
// Capability traits — strict `GameId` delegates.

impl crate::db_traits::sealed::Sealed for ClassicDb {}

impl ClassicDb {
    /// Converts one game to canonical PGN text (tags + replayed movetext).
    /// Chess960-flagged games additionally carry `Variant "Chess960"`
    /// next to the FEN/SetUp tags.
    pub fn game_pgn_text(&self, id: u32) -> crate::Result<String> {
        let idx = id as usize;
        let tags = self.tags_for(idx).ok_or_else(|| {
            crate::ChessBrowserError::Other(format!("Game {id} not found"))
        })?;
        let decoded = self.decoded_moves(idx)?;
        let initial_fen = decoded
            .initial_fen
            .clone()
            .unwrap_or_else(|| "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_string());
        let mut board = crate::BoardState::new(Some(&initial_fen))?;
        let mut moves = Vec::with_capacity(decoded.moves.len());
        for uci in &decoded.moves {
            let san = board.san_for_uci(uci)?;
            moves.push(crate::annotation::AnnotatedMove {
                san,
                uci: uci.clone(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            });
            board.apply_uci(uci)?;
        }
        let annotated = crate::annotation::AnnotatedGame {
            initial_comment: None,
            initial_tags: vec![],
            moves,
        };
        // Chess960 games carry a Variant tag next to FEN/SetUp for PGN
        // interoperability; the importer ignores unknown tags, and standard
        // games are unaffected.
        let raw_tags = if decoded.is_chess960 {
            vec![("Variant".to_string(), "Chess960".to_string())]
        } else {
            Vec::new()
        };
        crate::serialize_buffer_to_pgn(&raw_tags, &tags, &initial_fen, None, &annotated)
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
        let initial_fen = decoded
            .initial_fen
            .unwrap_or_else(|| "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_string());
        crate::build_game_view(id.0, initial_fen, &decoded.moves, None, &tags, None)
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
    use crate::types::GameResult;

    const MEGA_STEM: &str = "/home/rodrigo/iso-mnt/Mega Database 2010";

    fn mega() -> Option<&'static ClassicDb> {
        if !std::path::Path::new(MEGA_STEM).with_extension("cbh").exists() {
            return None;
        }
        static DB: std::sync::OnceLock<ClassicDb> = std::sync::OnceLock::new();
        Some(DB.get_or_init(|| ClassicDb::open(std::path::Path::new(MEGA_STEM)).unwrap()))
    }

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
    fn find_game(needle: &str, prefix: &[&str]) -> Option<(usize, Vec<String>)> {
        let db = mega()?;
        for id in db.players.ids_matching(needle) {
            for &idx in db.game_indices() {
                let entry = db.entry(idx as usize).unwrap();
                if entry.white_id() != id && entry.black_id() != id {
                    continue;
                }
                let Ok(game) = db.decoded_moves(idx as usize) else {
                    continue;
                };
                if game.moves.len() >= prefix.len()
                    && game.moves[..prefix.len()] == prefix.iter().map(|s| s.to_string()).collect::<Vec<_>>()[..]
                {
                    return Some((idx as usize, game.moves));
                }
            }
        }
        None
    }

    /// Fischer–Spassky 1972 game 6: black castles kingside (5...O-O), a
    /// code path the other fixture games never exercise. The 19th-century
    /// famous games are inline-annotated in Mega and need the (still
    /// unimplemented) annotation-block grammar for a full decode, so they
    /// are not usable as exact fixtures.
    #[test]
    fn fischer_spassky_1972_game6_castles() {
        let prefix = ["c2c4", "e7e6", "g1f3", "d7d5", "d2d4", "g8f6", "b1c3", "f8e7", "c1g5", "e8g8"];
        let Some((idx, _)) = find_game("Spassky", &prefix) else {
            panic!("Fischer–Spassky game 6 not found");
        };
        let tags = mega().unwrap().tags_for(idx).unwrap();
        // The record fields were historically misread as little-endian
        // (with a bogus +1800 date offset); these asserts pin the correct
        // big-endian decoding against exact real-world values.
        assert_eq!(tags.white_elo, Some(2785));
        assert_eq!(tags.black_elo, Some(2660));
        assert_eq!(tags.date.map(|d| d.year), Some(Some(1972)));
        assert_eq!(tags.date.map(|d| d.month), Some(Some(7)));
        assert_eq!(tags.date.map(|d| d.day), Some(Some(23)));
        assert_eq!(tags.result, Some(GameResult::WhiteWins));
        assert_eq!(tags.round.as_deref(), Some("6"));
    }

    /// Carlsen–Kramnik, Tal Memorial Moscow 2009 (round 1, a Nimzo-Indian
    /// draw): pins the big-endian Elo and date decoding against the exact
    /// FIDE-list values (2801/2772, both players' November 2009 ratings).
    /// The players met with both color assignments, so the search must pin
    /// the colors (Carlsen as white), not just either-side matching.
    #[test]
    fn carlsen_kramnik_tal_2009_elo_and_date() {
        let prefix = [
            "d2d4", "g8f6", "c2c4", "e7e6", "b1c3", "f8b4", "d1c2", "e8g8", "a2a3", "b4c3",
            "c2c3", "d7d5", "c4d5", "f6e4", "c3c2", "e6d5",
        ];
        let db = mega().unwrap();
        let carlsen_ids = db.players.ids_matching("Carlsen");
        let kramnik_ids = db.players.ids_matching("Kramnik");
        let mut found = None;
        for &idx in db.game_indices() {
            let entry = db.entry(idx as usize).unwrap();
            if !carlsen_ids.contains(&entry.white_id())
                || !kramnik_ids.contains(&entry.black_id())
            {
                continue;
            }
            let Ok(game) = db.decoded_moves(idx as usize) else { continue };
            if game.moves.len() >= prefix.len()
                && (0..prefix.len()).all(|i| game.moves[i] == prefix[i])
            {
                found = Some(idx as usize);
                break;
            }
        }
        let Some(idx) = found else {
            panic!("Carlsen–Kramnik Tal Memorial game not found");
        };
        let tags = db.tags_for(idx).unwrap();
        assert_eq!(tags.white.as_deref(), Some("Carlsen, Magnus"));
        assert_eq!(tags.black.as_deref(), Some("Kramnik, Vladimir"));
        assert_eq!(tags.white_elo, Some(2801));
        assert_eq!(tags.black_elo, Some(2772));
        assert_eq!(tags.date.map(|d| d.year), Some(Some(2009)));
        assert_eq!(tags.date.map(|d| d.month), Some(Some(11)));
        assert_eq!(tags.date.map(|d| d.day), Some(Some(5)));
        assert_eq!(tags.result, Some(GameResult::Draw));
    }

    /// Decode errors must be essentially nonexistent across a large sample,
    /// and the stored mainline length (byte 45) must agree with the decoded
    /// move count for the overwhelming majority of games. Games marked
    /// undecodable (header flag 0x05) are expected to fail and are counted
    /// separately. Also guards the big-endian header decoding: per-game
    /// dates must be calendar-plausible and ratings must be unset or in a
    /// real range (regression guard for the little-endian misreads that
    /// produced nonsense ratings/dates).
    #[test]
    fn sample_decodes_cleanly() {
        let Some(db) = mega() else { return };
        let indices = db.game_indices();
        let step = (indices.len() / 2000).max(1);
        let mut errors = 0usize;
        let mut expected_unsupported = 0usize;
        let mut checked = 0usize;
        let mut length_checked = 0usize;
        let mut length_mismatch = 0usize;
        let mut date_plausible = 0usize;
        let mut elo_plausible = 0usize;
        let mut elo_slots = 0usize;
        for &idx in indices.iter().step_by(step) {
            checked += 1;
            let entry = db.entry(idx as usize).unwrap();
            if let Some(d) = entry.date() {
                let y = d.year.unwrap_or(0);
                let m = d.month.unwrap_or(0);
                let day = d.day.unwrap_or(0);
                if (1400..=2010).contains(&y) && m <= 12 && day <= 31 {
                    date_plausible += 1;
                }
            }
            for elo in [entry.white_elo(), entry.black_elo()] {
                elo_slots += 1;
                if elo.is_none_or(|v| (400..=3000).contains(&v)) {
                    elo_plausible += 1;
                }
            }
            match db.decoded_moves(idx as usize) {
                Ok(game) => {
                    if let Some(stored) = entry.main_moves() {
                        length_checked += 1;
                        // Byte 45 counts full moves; the mainline ends on
                        // either side, so accept 2n or 2n-1 plies.
                        let plies = stored as usize;
                        if game.moves.len() != plies && game.moves.len() + 1 != plies {
                            length_mismatch += 1;
                        }
                    }
                }
                Err(e) => {
                    let msg = e.to_string();
                    if msg.contains("undecodable") {
                        expected_unsupported += 1;
                    } else {
                        errors += 1;
                    }
                }
            }
        }
        assert!(checked > 500, "sample too small: {checked}");
        let error_rate = errors as f64 / checked as f64;
        assert!(
            error_rate < 0.005,
            "decode errors {errors}/{checked} ({error_rate:.4}), expected-unsupported {expected_unsupported}"
        );
        if length_checked > 0 {
            let mismatch_rate = length_mismatch as f64 / length_checked as f64;
            assert!(
                mismatch_rate < 0.05,
                "mainline length mismatches {length_mismatch}/{length_checked} ({mismatch_rate:.4})"
            );
        }
        let date_rate = date_plausible as f64 / checked as f64;
        assert!(
            date_rate > 0.99,
            "implausible per-game dates: {date_rate:.4} plausible ({date_plausible}/{checked})"
        );
        let elo_rate = elo_plausible as f64 / elo_slots as f64;
        assert!(
            elo_rate > 0.999,
            "implausible ratings: {elo_rate:.4} plausible ({elo_plausible}/{elo_slots})"
        );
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

    /// The eight Chess960 games in Mega Database 2010 (Aronian–Svidler,
    /// Wch Chess960 Mainz 2006, records 3651220-3651227) must decode and
    /// replay exactly against the published PGNs: start-position FEN and
    /// every single SAN move. Ground truth: the pgn4web Chess960 WCh 2006
    /// game file. Skipped when the database is not mounted.
    #[test]
    fn mega_chess960_mainz_2006_replays_exactly() {
        // Either mount point works; skip silently when neither is mounted.
        let stems = [
            "/home/rodrigo/iso-mnt/Mega Database 2010",
            "/media/jellybox/Shared/chess/MegaDatabase2010/Mega Database 2010",
        ];
        let Some(db) = stems
            .iter()
            .map(std::path::Path::new)
            .find(|p| p.with_extension("cbh").exists())
            .map(|p| ClassicDb::open(p).expect("open Mega"))
        else {
            return;
        };
        const REF: [(&str, &str); 8] = [
            (
                "nbbrnkrq/pppppppp/8/8/8/8/PPPPPPPP/NBBRNKRQ",
                "c4 c5 d4 cxd4 Rxd4 Be5 Rd1 O-O Nf3 Bf6 Nc2 g6 b3 Nac7 Ne3 Bb2 O-O Bxc1 Rxc1 Nf6 h3 b6 Qh2 d6 Qg3 Qg7 Qh4 Bb7 Rfd1 Rc8 Nd4 Rfd8 Rc3 e6 Nef5 exf5 Nxf5 g5 Qg3 Nh5 Qe3 Qf6 Ne7+ Kf8 Nxc8 Rxc8 Qd2 Nf4 Rg3 Rd8 Bxh7 Nce6 e3 Nh5 Rg4 Qh6 Bf5 Neg7 Qc2 Qf6 Be4 Bc8 Bf3 Qe5 Re4 Bf5 Rxe5 Bxc2 Rd2 Bg6 Bxh5 Nxh5 Rxg5 Nf6 f3 Ke7 e4 Nh7 Rgd5 f6 f4",
            ),
            (
                "bqnrkbrn/pppppppp/8/8/8/8/PPPPPPPP/BQNRKBRN",
                "c4 Ng6 e3 e6 f4 b6 b3 d5 cxd5 Bxd5 Ng3 Nd6 Bd3 Qa8 e4 Bc6 Nce2 Nb5 Qc2 Bc5 Bxb5 Bxb5 d4 Bb4+ Kf2 O-O f5 exf5 Nxf5 Ne7 Neg3 Nxf5 Nxf5 Bd7 g4 Rde8 Kf3 f6 d5 Rf7 h4 Bf8 h5 c6 d6 c5 Rge1 g6 hxg6 hxg6 Nh4 f5 gxf5 gxf5 Rg1+ Kh7 Ng6 Bh6 Ne5 Rxe5 Bxe5 fxe4+ Ke2 Rf5 Qc4 Qe8 Bg3 Bb5 d7 Bxc4+ bxc4 Qh5+ Ke1 Qf3",
            ),
            (
                "bnrkrbnq/pppppppp/8/8/8/8/PPPPPPPP/BNRKRBNQ",
                "b3 b6 e4 e5 Nf3 f6 Bc4 Bc5 Qf1 Ne7 O-O-O Nbc6 Ba6 Rb8 Bc4 Qf8 Nc3 Nd4 Nxd4 Bxd4 Kb1 Nc8 f4 Nd6 Bd3 b5 Nxb5 Nxb5 Bxb5 Bxa1 Kxa1 exf4 Qd3 Qd6 Qxd6 cxd6 Bd3 f5 exf5 Bxg2 Rg1 f3 Bf1 O-O Bxg2 fxg2 Rxg2 Rxf5 Rg4 Kf7 Kb2 g5 Rd4 Rb6 h4 h6 hxg5 hxg5 Rh1 Kg7 c4 d5 c5 Rc6 b4 d6 cxd6 Rxd6 a4 a6 Kc3 Rb6 b5 axb5 a5 Rc6+ Kb4 Rc4+ Rxc4 bxc4 a6 Rf8 Kc5 Kg6 a7 g4 Kxd5 Ra8 Ra1 g3 Kc6 Kf5 Kb7 Rxa7+ Rxa7 Ke4 Ra3 Kf4 Rc3",
            ),
            (
                "bbqrknrn/pppppppp/8/8/8/8/PPPPPPPP/BBQRKNRN",
                "c4 c5 b3 b6 Nhg3 Nhg6 Ne3 Ne6 Nd5 Nef4 Nxf4 Bxf4 e3 Bb8 d4 cxd4 Bxd4 O-O e4 d5 exd5 e6 O-O exd5 c5 bxc5 Qxc5 Nf4 Nf5 Qxc5 Bxc5 Rfe8 Nd4 Ne6 Ba3 Nxd4 Rxd4 Bc6 Bd3 Be5 Rh4 g6 Bc1 Rc8 Ba6 Rcd8 Rh3 d4 f4 Bc7 Bd3 Re3 Rg3 Bb6 Bd2 f5 Kf2 Be4 Bc4+ Kg7 Rd1 Rc3 Rc1 Rc2 Ke2 Rxa2 Kd1 d3 b4 Rc2 Rxc2 dxc2+ Kc1 Bc7",
            ),
            (
                "bnqrnbkr/pppppppp/8/8/8/8/PPPPPPPP/BNQRNBKR",
                "c4 c5 b3 b6 Nf3 e6 d4 cxd4 Nxd4 Nc6 Nf3 Be7 Nc3 O-O g3 Nf6 Bg2 Nb4 O-O d5 a3 Na6 cxd5 Nxd5 b4 Nxc3 Bxc3 Rxd1 Rxd1 Rd8 Rxd8+ Bxd8 Qb2 f6 Bh3 Nc7 Nd4 Qd7 Bg4 f5 Bf3 Nd5 Qb3 Nxc3 Qxc3 Bf6 Bxa8 Bxd4 Qd3 Qd8 Bb7 Kf7 Ba6 Bf6 Qb3 Ke7 Bc4 Qd6 Qf3 Be5 Bb3 Kf6 h4 Bb2 g4 Bxa3 Qc3+ Kg6 h5+ Kh6 g5+ Kxh5 Qxg7 Kg4 g6 h5 Qc3",
            ),
            (
                "qnrkbrnb/pppppppp/8/8/8/8/PPPPPPPP/QNRKBRNB",
                "d4 g6 Nf3 c5 d5 d6 a4 Na6 c4 Bd7 Bc3 Nf6 b3 O-O-O O-O Ne4 Bxh8 Rxh8 g3 Qb8 Ne1 Nf6 Nd3 h5 b4 h4 b5 Nc7 Nd2 Rh6 Nf3 hxg3 fxg3 Rdh8 Ng5 Rxh2 Bg2 R8h5 Nxf7 Ng4 Nf4 Ne3 Rf3 Nxg2 Nxh5 Rxh5 Kxg2 Bh3+ Kg1 Ne8 a5 Bf5 Re3 e5 dxe6 Qc7 e7 Rh7 Ng5 Rxe7 b6",
            ),
            (
                "rbbqnknr/pppppppp/8/8/8/8/PPPPPPPP/RBBQNKNR",
                "c4 c6 Ngf3 d5 cxd5 cxd5 d4 Ngf6 O-O O-O Nd3 Bf5 Nh4 Be4 f3 Bxd3 Qxd3 Qb6 b3 Nd6 Kh1 Rc8 g3 a6 Bd2 Qd8 Bc2 Bc7 Rac1 Ba5 b4 Bb6 Bg5 g6 Bb3 Rxc1 Rxc1 Rc8 g4 Nb5 Rxc8 Qxc8 Be3 Qc3 g5 Qe1+ Kg2 Nh5 Kh3 e6 a4 Nc3 Ng2 Qxe2 Qxe2 Nxe2 Bd1 Nc3 Bc2 Na2 b5 axb5 axb5 Nc3 Bd3 Nd1 Bg1 Kf8 Kg4 Ke7 f4 Ng7 Ne1 Nf5 Nc2 Nc3 h4 Bc7 Bf2 h5+ gxh6 Nxh6+ Kg5 Nf5 h5 gxh5 Kxh5 Ne4",
            ),
            (
                "bqrknbrn/pppppppp/8/8/8/8/PPPPPPPP/BQRKNBRN",
                "c4 Ng6 Nf3 Nf6 Ng5 Ke8 e3 c5 f4 b6 b3 e6 Bd3 Nxf4 exf4 Qxf4 Nf3 Bd6 O-O-O Bxf3 gxf3 g6 Ng3 Be5 Ne2",
            ),
        ];
        let norm = |s: &str| s.trim_end_matches(['+', '#']).to_string();
        // Record ids are stable for the read-only Mega Database 2010 image;
        // the placement assert catches any mismatch.
        for (offset, (ref_placement, ref_sans)) in REF.iter().enumerate() {
            let id = 3651220u32 + offset as u32;
            let decoded = db.decoded_moves(id as usize)
                .unwrap_or_else(|e| panic!("record {id} must decode: {e}"));
            assert!(decoded.is_chess960, "record {id} flagged Chess960");
            let fen = decoded.initial_fen.clone().unwrap();
            assert_eq!(
                fen,
                format!("{ref_placement} w KQkq - 0 1"),
                "record {id} FEN"
            );
            let mut board = crate::BoardState::new(Some(&fen)).expect("setup parses");
            for (ply, (uci, exp)) in decoded
                .moves
                .iter()
                .zip(ref_sans.split_whitespace())
                .enumerate()
            {
                let san = board
                    .san_for_uci(uci)
                    .unwrap_or_else(|e| panic!("record {id} ply {ply} uci {uci}: {e}"));
                assert_eq!(
                    norm(&san),
                    norm(exp),
                    "record {id} ply {ply}: uci {uci} decoded {san}, expected {exp}"
                );
                board.apply_uci(uci).expect("apply");
            }
            assert_eq!(
                decoded.moves.len(),
                ref_sans.split_whitespace().count(),
                "record {id} ply count"
            );
        }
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
}
