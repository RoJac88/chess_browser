//! Classic CBH (ChessBase 6–16) read-only implementation.
//! Moves + metadata only; annotations/multimedia/keys deferred.

mod cbh;
mod cbg;
mod cbp;
mod cbt;
mod page;

pub use cbh::{CbhEntry, CbhHeader, CBH_ENTRY_SIZE, CBH_HEADER_SIZE};
pub use cbg::DecodedGame;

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

    /// Finds games where one side is any player matching `needle` and the
    /// decoded moves start with `prefix`; returns (record index, moves).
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
    /// undecodable (header flag 0x05) or Chess960 (flag 0x0a) are expected
    /// to fail and are counted separately. Also guards the big-endian
    /// header decoding: per-game dates must be calendar-plausible and
    /// ratings must be unset or in a real range (regression guard for the
    /// little-endian misreads that produced nonsense ratings/dates).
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
                    if msg.contains("undecodable") || msg.contains("Chess960") {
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
}
