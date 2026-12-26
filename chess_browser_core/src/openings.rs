//! Opening names: the ECO code and name of a position, or of a game.
//!
//! The names are the Lichess [`chess-openings`] data set (public domain,
//! CC0), embedded from `data/openings/*.tsv`. Each row gives an ECO code, a
//! name and the move line that defines it. The table is keyed by the position
//! the line reaches, with the same Zobrist key as the exact-position index
//! ([`BoardState::hash`]), so a game that reaches a named position by another
//! move order (a transposition) gets the same name.
//!
//! A game takes the name of the *last* named position on its main line within
//! [`MAX_PLIES`] half-moves, which is how the data set is meant to be read
//! ("play moves backwards until a named position is found").
//!
//! The table is built from the embedded text on first use.
//!
//! [`chess-openings`]: https://github.com/lichess-org/chess-openings

use std::sync::OnceLock;

use crate::Result;
use crate::board::BoardState;

/// The data set, one file per ECO volume (A to E). Each starts with an
/// `eco\tname\tpgn` header row.
const TSV_FILES: [&str; 5] = [
    include_str!("../data/openings/a.tsv"),
    include_str!("../data/openings/b.tsv"),
    include_str!("../data/openings/c.tsv"),
    include_str!("../data/openings/d.tsv"),
    include_str!("../data/openings/e.tsv"),
];

/// How deep into a game [`classify_hashes`] and [`classify_game`] look for a
/// named position, in half-moves. Every line in the data set fits within it
/// (a test checks this), so the cap only stops a later transposition into a
/// named position from renaming a game that has long left the opening.
pub const MAX_PLIES: usize = 40;

/// One named opening from the data set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Opening {
    /// ECO code, `A00` to `E99`.
    pub eco: &'static str,
    /// Full English name, `Family: Variation, Subvariation`, e.g.
    /// `Sicilian Defense: Najdorf Variation, English Attack`.
    pub name: &'static str,
    /// The move line that defines the opening, as PGN movetext
    /// (`1. e4 c5 2. Nf3 d6`). A game may reach the same position by another
    /// move order.
    pub moves: &'static str,
}

impl Opening {
    /// The opening family: the name up to its colon (`Sicilian Defense`), or
    /// the whole name when it has no variation.
    pub fn family(&self) -> &'static str {
        self.name
            .split_once(':')
            .map_or(self.name, |(family, _)| family)
    }

    /// The variation: the name after its colon (`Najdorf Variation, English
    /// Attack`), if there is one.
    pub fn variation(&self) -> Option<&'static str> {
        self.name
            .split_once(':')
            .map(|(_, variation)| variation.trim_start())
    }
}

/// An opening's ECO code and name, as positions sent to the frontend carry
/// them (game tree nodes, move results, book moves).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct OpeningName {
    pub eco: String,
    pub name: String,
}

impl From<&Opening> for OpeningName {
    fn from(opening: &Opening) -> Self {
        Self {
            eco: opening.eco.to_owned(),
            name: opening.name.to_owned(),
        }
    }
}

/// The [`OpeningName`] of this exact position, if it is named.
pub fn name_at(board: &BoardState) -> Option<OpeningName> {
    lookup(board).map(OpeningName::from)
}

/// The opening a game was classified as, and where it was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    pub opening: &'static Opening,
    /// Half-moves from the game's initial position to the named position:
    /// `0` is the initial position itself, `1` the position after White's
    /// first move.
    pub ply: usize,
}

/// The opening named at this exact position, if any.
pub fn lookup(board: &BoardState) -> Option<&'static Opening> {
    lookup_hash(board.hash())
}

/// [`lookup`] by position key, as [`BoardState::hash`] computes it.
pub fn lookup_hash(hash: u64) -> Option<&'static Opening> {
    table().get(hash)
}

/// Classifies a game from the keys of its main-line positions, in order,
/// starting with the initial position (ply 0). Only the first
/// [`MAX_PLIES`] half-moves are looked at; the last named position among
/// them wins.
pub fn classify_hashes(hashes: impl IntoIterator<Item = u64>) -> Option<Classification> {
    let table = table();
    let mut found = None;
    for (ply, hash) in hashes.into_iter().take(MAX_PLIES + 1).enumerate() {
        if let Some(opening) = table.get(hash) {
            found = Some(Classification { opening, ply });
        }
    }
    found
}

/// Classifies a game from its initial position (FEN) and main-line moves
/// (UCI), as [`classify_hashes`] does. Replay stops at the first move that
/// is not legal, keeping the classification so far.
pub fn classify_game<S: AsRef<str>>(
    initial_fen: &str,
    ucis: &[S],
) -> Result<Option<Classification>> {
    let mut board = BoardState::new(Some(initial_fen))?;
    let positions = std::iter::once(board.hash()).chain(
        ucis.iter()
            .map_while(move |uci| board.apply_uci(uci.as_ref()).ok().map(|()| board.hash())),
    );
    Ok(classify_hashes(positions))
}

struct Table {
    openings: Vec<Opening>,
    /// `(position key, index into openings)`, sorted by key, one entry per
    /// position.
    by_position: Vec<(u64, u32)>,
}

impl Table {
    fn get(&self, hash: u64) -> Option<&Opening> {
        let i = self
            .by_position
            .binary_search_by_key(&hash, |&(key, _)| key)
            .ok()?;
        Some(&self.openings[self.by_position[i].1 as usize])
    }
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(build_table)
}

fn build_table() -> Table {
    let mut openings = Vec::new();
    let mut by_position = Vec::new();
    for row in rows() {
        // Every embedded row parses and replays (see the tests); skipping a
        // bad one keeps a damaged copy of the data from failing classification.
        let Some(opening) = parse_row(row) else {
            continue;
        };
        let Some((hash, _plies)) = line_position(opening.moves) else {
            continue;
        };
        by_position.push((hash, openings.len() as u32));
        openings.push(opening);
    }
    // A stable sort keeps rows that reach the same position in file order;
    // the first of them names it.
    by_position.sort_by_key(|&(hash, _)| hash);
    by_position.dedup_by_key(|&mut (hash, _)| hash);
    Table {
        openings,
        by_position,
    }
}

/// Every data row of the embedded files, headers left out.
fn rows() -> impl Iterator<Item = &'static str> {
    TSV_FILES
        .into_iter()
        .flat_map(|file| file.lines().skip(1))
        .filter(|row| !row.is_empty())
}

/// Splits an `eco\tname\tpgn` row.
fn parse_row(row: &'static str) -> Option<Opening> {
    let mut columns = row.split('\t');
    let opening = Opening {
        eco: columns.next()?,
        name: columns.next()?,
        moves: columns.next()?,
    };
    columns.next().is_none().then_some(opening)
}

/// Replays a PGN move line from the standard starting position, returning
/// the key of the position it reaches and its length in half-moves.
fn line_position(moves: &str) -> Option<(u64, usize)> {
    let mut board = BoardState::new(None).ok()?;
    let mut plies = 0;
    for token in moves.split_ascii_whitespace() {
        if is_move_number(token) {
            continue;
        }
        board.apply_san(token).ok()?;
        plies += 1;
    }
    Some((board.hash(), plies))
}

/// `1.`, `12.` or `12...`.
fn is_move_number(token: &str) -> bool {
    let digits = token.trim_end_matches('.');
    digits.len() < token.len() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    /// Plays SAN moves from the start, returning their UCI text.
    fn ucis(san: &str) -> Vec<String> {
        let mut board = BoardState::new(None).unwrap();
        san.split_ascii_whitespace()
            .filter(|t| !is_move_number(t))
            .map(|t| board.apply_san_with_uci(t).unwrap())
            .collect()
    }

    fn classify(san: &str) -> Option<Classification> {
        classify_game(START_FEN, &ucis(san)).unwrap()
    }

    /// The position key reached by SAN moves from the start.
    fn hash_after(san: &str) -> u64 {
        line_position(san).unwrap().0
    }

    #[test]
    fn every_row_parses_replays_and_fits_the_search_depth() {
        let mut count = 0;
        for row in rows() {
            let opening = parse_row(row).unwrap_or_else(|| panic!("bad row: {row}"));
            let eco = opening.eco.as_bytes();
            assert!(
                eco.len() == 3
                    && (b'A'..=b'E').contains(&eco[0])
                    && eco[1..].iter().all(u8::is_ascii_digit),
                "bad ECO code: {row}"
            );
            assert!(!opening.name.is_empty(), "no name: {row}");
            let (_, plies) = line_position(opening.moves)
                .unwrap_or_else(|| panic!("line does not replay: {row}"));
            assert!((1..=MAX_PLIES).contains(&plies), "{plies} plies: {row}");
            count += 1;
        }
        // Volumes A to E, about 3,900 names; this only guards against an
        // emptied or truncated copy of the data.
        assert!(count > 3_000, "{count} rows");
    }

    #[test]
    fn every_row_names_its_own_position() {
        // No two rows reach the same position, so no name is hidden by
        // another. If an update breaks this, the first row in file order
        // wins (see `build_table`); decide whether that is the right one.
        for row in rows() {
            let opening = parse_row(row).unwrap();
            let (hash, _) = line_position(opening.moves).unwrap();
            assert_eq!(lookup_hash(hash), Some(&opening), "row: {row}");
        }
        assert_eq!(table().by_position.len(), rows().count());
    }

    #[test]
    fn looks_up_positions() {
        let board = |fen: &str| BoardState::new(Some(fen)).unwrap();
        assert_eq!(lookup(&board(START_FEN)), None);
        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let opening = lookup(&board(after_e4)).unwrap();
        assert_eq!((opening.eco, opening.name), ("B00", "King's Pawn Game"));
        // Many programs write the en passant square after every double
        // step; it is not part of the position when no capture is possible.
        let with_ep = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
        assert_eq!(lookup(&board(with_ep)), Some(opening));
    }

    #[test]
    fn a_game_takes_the_last_named_position() {
        let najdorf = classify("1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6").unwrap();
        assert_eq!(najdorf.opening.eco, "B90");
        assert_eq!(najdorf.opening.name, "Sicilian Defense: Najdorf Variation");
        assert_eq!(najdorf.ply, 10);

        let english_attack = classify(
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3 e5 7. Nb3 Be6 8. f3",
        )
        .unwrap();
        assert_eq!(
            english_attack.opening.name,
            "Sicilian Defense: Najdorf Variation, English Attack"
        );
        assert_eq!(english_attack.ply, 15);
    }

    #[test]
    fn a_game_keeps_its_name_after_leaving_the_book() {
        // 6. h3 is a named line; the queen and rook moves after it are not.
        let game = classify(
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. h3 Qa5 7. Rb1 Qc7 8. Ra1 Qa5",
        )
        .unwrap();
        assert_eq!(
            game.opening.name,
            "Sicilian Defense: Najdorf Variation, Adams Attack"
        );
        assert_eq!(game.ply, 11);
    }

    #[test]
    fn transpositions_get_the_same_name() {
        let queens_gambit = classify("1. d4 d5 2. c4 e6 3. Nc3 Nf6").unwrap();
        let english = classify("1. c4 Nf6 2. Nc3 e6 3. d4 d5").unwrap();
        assert_eq!(
            queens_gambit.opening.name,
            "Queen's Gambit Declined: Normal Defense"
        );
        assert_eq!(english, queens_gambit);
    }

    #[test]
    fn games_without_a_named_position_are_unclassified() {
        // The start position has no name; neither does an endgame set-up.
        assert_eq!(classify(""), None);
        let fen = "8/8/8/4k3/8/8/4K3/8 w - - 0 1";
        assert_eq!(classify_game(fen, &["e2e3"]).unwrap(), None);
    }

    #[test]
    fn a_later_transposition_renames_the_game() {
        // The knights go home and come back: after the unnamed positions in
        // between, 3. Nf3 is the position of 1. Nf3 again.
        let game = classify("1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3").unwrap();
        assert_eq!((game.opening.name, game.ply), ("Zukertort Opening", 5));
    }

    #[test]
    fn looks_no_deeper_than_the_search_depth() {
        let sicilian = hash_after("1. e4 c5");
        let filler = |n: usize| (0..n as u64).map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let at = |ply: usize| classify_hashes(filler(ply).chain([sicilian]));
        assert_eq!(at(MAX_PLIES).map(|c| c.ply), Some(MAX_PLIES));
        assert_eq!(at(MAX_PLIES + 1), None);
    }

    #[test]
    fn replay_stops_at_an_illegal_move() {
        let game = classify_game(START_FEN, &["e2e4", "c7c5", "e1e8", "g1f3"]).unwrap();
        assert_eq!(
            game.map(|c| (c.opening.name, c.ply)),
            Some(("Sicilian Defense", 2))
        );
        assert!(classify_game("not a fen", &["e2e4"]).is_err());
    }

    #[test]
    fn a_game_can_start_in_a_named_position() {
        let ruy_lopez = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
        let game = classify_game::<&str>(ruy_lopez, &[]).unwrap().unwrap();
        assert_eq!(
            (game.opening.eco, game.opening.name, game.ply),
            ("C60", "Ruy Lopez", 0)
        );
    }

    #[test]
    fn splits_family_and_variation() {
        let english_attack = classify("1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3")
            .unwrap()
            .opening;
        assert_eq!(english_attack.family(), "Sicilian Defense");
        assert_eq!(
            english_attack.variation(),
            Some("Najdorf Variation, English Attack")
        );
        let ruy_lopez = classify("1. e4 e5 2. Nf3 Nc6 3. Bb5").unwrap().opening;
        assert_eq!(
            (ruy_lopez.family(), ruy_lopez.variation()),
            ("Ruy Lopez", None)
        );
    }

    #[test]
    fn recognises_move_numbers() {
        for token in ["1.", "12.", "12...", "3..."] {
            assert!(is_move_number(token), "{token}");
        }
        for token in ["e4", ".", "...", "1", "O-O", "1.e4"] {
            assert!(!is_move_number(token), "{token}");
        }
    }
}
