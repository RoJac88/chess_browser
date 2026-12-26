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
//! Each game stores its classification as an [`OpeningKey`], a small integer
//! that orders games by ECO code, so game lists can sort and filter by
//! opening without replaying games.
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

/// Bits of an [`OpeningKey`] below its ECO code, which hold a hash of the
/// opening's name.
const NAME_BITS: u32 = 22;
const NAME_MASK: u32 = (1 << NAME_BITS) - 1;

/// The number of ECO codes, `A00` to `E99`.
pub const ECO_COUNT: u16 = 500;

/// The number of an ECO code: `A00` is 0 and `E99` is 499. Case is ignored;
/// anything else is `None`.
pub fn parse_eco(code: &str) -> Option<u16> {
    let bytes = code.trim().as_bytes();
    let [volume, tens, units] = bytes else {
        return None;
    };
    let volume = volume.to_ascii_uppercase();
    if !(b'A'..=b'E').contains(&volume) || !tens.is_ascii_digit() || !units.is_ascii_digit() {
        return None;
    }
    Some(u16::from(volume - b'A') * 100 + u16::from(tens - b'0') * 10 + u16::from(units - b'0'))
}

/// The ECO code numbered `number` (see [`parse_eco`]), e.g. `B90`.
pub fn eco_code(number: u16) -> Option<String> {
    (number < ECO_COUNT).then(|| format!("{}{:02}", char::from(b'A' + (number / 100) as u8), number % 100))
}

/// A game's opening as one small integer, stored with each game so game lists
/// can sort and filter by opening.
///
/// The ECO code takes the high bits and a hash of the name the low
/// [`NAME_BITS`], so keys sort by ECO code and an ECO range is a key range.
/// A key depends only on the ECO code and the name's text, never on where the
/// name sits in the data, so stored keys keep their meaning when the data set
/// is updated: a renamed opening's old key just stops naming anything. A test
/// checks that no two names under one ECO code share a key.
///
/// A key with no name bits holds an ECO code alone, as ChessBase headers
/// record it. Every key is positive and below 2^31.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpeningKey(u32);

impl OpeningKey {
    /// The key of a named opening. `None` only for a malformed ECO code,
    /// which the embedded data never has.
    pub fn of(opening: &Opening) -> Option<Self> {
        let eco = parse_eco(opening.eco)?;
        Some(Self::from_parts(eco, name_hash(opening.name)))
    }

    /// A key for an ECO code alone, numbered as [`parse_eco`] does.
    pub fn eco_only(eco: u16) -> Option<Self> {
        (eco < ECO_COUNT).then(|| Self::from_parts(eco, 0))
    }

    fn from_parts(eco: u16, name: u32) -> Self {
        Self((u32::from(eco) + 1) << NAME_BITS | name)
    }

    /// A key read back from storage. Values no key has, including the 0
    /// stored for games without a named opening, give `None`.
    pub fn from_stored(value: i64) -> Option<Self> {
        let value = u32::try_from(value).ok()?;
        let eco = (value >> NAME_BITS).checked_sub(1)?;
        (eco < u32::from(ECO_COUNT)).then_some(Self(value))
    }

    /// The key as stored.
    pub fn get(self) -> u32 {
        self.0
    }

    /// The ECO code's number (see [`parse_eco`]).
    pub fn eco_number(self) -> u16 {
        ((self.0 >> NAME_BITS) - 1) as u16
    }

    /// The ECO code, e.g. `B90`.
    pub fn eco(self) -> String {
        eco_code(self.eco_number()).unwrap_or_default()
    }

    /// The opening this key names, if this build's data has it. ECO-only
    /// keys name none.
    pub fn opening(self) -> Option<&'static Opening> {
        table().by_key(self)
    }

    /// The smallest and largest key with an ECO code numbered from `min` to
    /// `max`, inclusive.
    pub fn eco_bounds(min: u16, max: u16) -> (u32, u32) {
        let low = Self::from_parts(min.min(ECO_COUNT - 1), 0).0;
        let high = Self::from_parts(max.min(ECO_COUNT - 1), NAME_MASK).0;
        (low, high)
    }
}

/// The name part of an [`OpeningKey`]: 64-bit FNV-1a of the name, folded into
/// 1 to 2^22 - 1 (0 marks an ECO-only key). FNV is spelled out here so the
/// value can never change with a library or compiler upgrade.
fn name_hash(name: &str) -> u32 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash % u64::from(NAME_MASK)) as u32 + 1
}

/// The keys of every opening whose name contains `pattern`, ignoring case,
/// in ascending order. An empty pattern matches every name.
pub fn keys_named_like(pattern: &str) -> Vec<OpeningKey> {
    let pattern = pattern.trim().to_lowercase();
    table()
        .by_key
        .iter()
        .filter(|&&(_, index)| table().openings[index as usize].name.to_lowercase().contains(&pattern))
        .map(|&(key, _)| key)
        .collect()
}

/// A fingerprint of the embedded data. A database records the fingerprint
/// its games were classified with, so an updated data set can be noticed.
pub fn data_fingerprint() -> u64 {
    static FINGERPRINT: OnceLock<u64> = OnceLock::new();
    *FINGERPRINT.get_or_init(|| {
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        for file in TSV_FILES {
            hasher.update(file.as_bytes());
        }
        hasher.digest()
    })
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
    let table = table();
    // A named position on other squares cannot be this one. Most positions
    // of a game fail this test, which is far cheaper than their hash.
    if !table.occupancy_filter.may_contain(board.occupied()) {
        return None;
    }
    table.get(board.hash())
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

/// The [`OpeningKey`] of a game's main-line position keys, as
/// [`classify_hashes`] classifies them; `None` when no position is named.
pub fn classify_key(hashes: impl IntoIterator<Item = u64>) -> Option<OpeningKey> {
    classify_hashes(hashes).and_then(|found| OpeningKey::of(found.opening))
}

/// The [`OpeningKey`] of a game from its initial position and main-line
/// moves, as [`classify_game`] classifies it. A game that cannot be replayed
/// from the start has none.
pub fn classify_game_key<S: AsRef<str>>(initial_fen: &str, ucis: &[S]) -> Option<OpeningKey> {
    classify_game(initial_fen, ucis)
        .ok()
        .flatten()
        .and_then(|found| OpeningKey::of(found.opening))
}

struct Table {
    openings: Vec<Opening>,
    /// `(position key, index into openings)`, sorted by key, one entry per
    /// position.
    by_position: Vec<(u64, u32)>,
    /// `(opening key, index into openings)`, sorted by key, one entry per
    /// distinct ECO code and name.
    by_key: Vec<(OpeningKey, u32)>,
    /// The position keys of `by_position`: most positions of a game are not
    /// named, and this tells so before the binary search.
    position_filter: KeyFilter,
    /// The occupied squares of every named position.
    occupancy_filter: KeyFilter,
}

/// A set of 64-bit values that can answer "maybe" for a value it does not
/// hold but never "no" for one it does. With the table's 3,800 or so
/// values, about one value in 17 that is not in the set still gets a
/// "maybe". It takes 8 KiB, so it stays in cache while a file is read.
struct KeyFilter(Box<[u64]>);

impl KeyFilter {
    const BITS: u32 = 16;

    fn new(values: impl IntoIterator<Item = u64>) -> Self {
        let mut words = vec![0u64; (1 << Self::BITS) / 64].into_boxed_slice();
        for value in values {
            let (word, bit) = Self::slot(value);
            words[word] |= bit;
        }
        Self(words)
    }

    fn may_contain(&self, value: u64) -> bool {
        let (word, bit) = Self::slot(value);
        self.0[word] & bit != 0
    }

    /// The top bits of the value times an odd constant (Fibonacci hashing),
    /// which spreads bitboards as well as position keys.
    fn slot(value: u64) -> (usize, u64) {
        let slot = (value.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - Self::BITS)) as usize;
        (slot / 64, 1 << (slot % 64))
    }
}

impl Table {
    fn get(&self, hash: u64) -> Option<&Opening> {
        if !self.position_filter.may_contain(hash) {
            return None;
        }
        let i = self
            .by_position
            .binary_search_by_key(&hash, |&(key, _)| key)
            .ok()?;
        Some(&self.openings[self.by_position[i].1 as usize])
    }

    fn by_key(&self, key: OpeningKey) -> Option<&Opening> {
        let i = self.by_key.binary_search_by_key(&key, |&(k, _)| k).ok()?;
        Some(&self.openings[self.by_key[i].1 as usize])
    }
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(build_table)
}

fn build_table() -> Table {
    let mut openings = Vec::new();
    let mut by_position = Vec::new();
    let mut by_key = Vec::new();
    let mut occupancies = Vec::new();
    for row in rows() {
        // Every embedded row parses and replays (see the tests); skipping a
        // bad one keeps a damaged copy of the data from failing classification.
        let Some(opening) = parse_row(row) else {
            continue;
        };
        let Some((board, _plies)) = line_board(opening.moves) else {
            continue;
        };
        let hash = board.hash();
        let Some(key) = OpeningKey::of(&opening) else {
            continue;
        };
        by_position.push((hash, openings.len() as u32));
        occupancies.push(board.occupied());
        by_key.push((key, openings.len() as u32));
        openings.push(opening);
    }
    // A stable sort keeps rows that reach the same position in file order;
    // the first of them names it.
    by_position.sort_by_key(|&(hash, _)| hash);
    by_position.dedup_by_key(|&mut (hash, _)| hash);
    // Rows sharing an ECO code and name share a key (a test checks that
    // different names never do).
    by_key.sort_by_key(|&(key, _)| key);
    by_key.dedup_by_key(|&mut (key, _)| key);
    let position_filter = KeyFilter::new(by_position.iter().map(|&(hash, _)| hash));
    Table {
        openings,
        by_position,
        by_key,
        position_filter,
        occupancy_filter: KeyFilter::new(occupancies),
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
/// the position it reaches and its length in half-moves.
fn line_board(moves: &str) -> Option<(BoardState, usize)> {
    let mut board = BoardState::new(None).ok()?;
    let mut plies = 0;
    for token in moves.split_ascii_whitespace() {
        if is_move_number(token) {
            continue;
        }
        board.apply_san(token).ok()?;
        plies += 1;
    }
    Some((board, plies))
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
        line_board(san).unwrap().0.hash()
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
            let (_, plies) = line_board(opening.moves)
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
        // Both lookups, so neither filter turns a named position away.
        for row in rows() {
            let opening = parse_row(row).unwrap();
            let (board, _) = line_board(opening.moves).unwrap();
            assert_eq!(lookup(&board), Some(&opening), "row: {row}");
            assert_eq!(lookup_hash(board.hash()), Some(&opening), "row: {row}");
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
    fn no_two_names_share_a_key() {
        let mut names: std::collections::HashMap<OpeningKey, (&str, &str)> =
            std::collections::HashMap::new();
        for row in rows() {
            let opening = parse_row(row).unwrap();
            let key = OpeningKey::of(&opening).unwrap();
            let named = (opening.eco, opening.name);
            let first = *names.entry(key).or_insert(named);
            assert_eq!(first, named, "key {key:?} is shared");
            assert_eq!(key.eco(), opening.eco);
            assert!(key.get() > 0 && key.get() < 1 << 31);
            assert_eq!(OpeningKey::from_stored(i64::from(key.get())), Some(key));
            let found = key.opening().unwrap();
            assert_eq!((found.eco, found.name), named);
        }
        assert_eq!(names.len(), table().by_key.len());
    }

    #[test]
    fn keys_sort_by_eco_code() {
        let key = |san: &str| OpeningKey::of(classify(san).unwrap().opening).unwrap();
        let sicilian = key("1. e4 c5");
        let najdorf = key("1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6");
        let ruy_lopez = key("1. e4 e5 2. Nf3 Nc6 3. Bb5");
        assert_eq!((sicilian.eco(), najdorf.eco(), ruy_lopez.eco()), ("B20".into(), "B90".into(), "C60".into()));
        assert!(sicilian < najdorf && najdorf < ruy_lopez);

        let (low, high) = OpeningKey::eco_bounds(parse_eco("B90").unwrap(), parse_eco("B99").unwrap());
        assert!((low..=high).contains(&najdorf.get()));
        assert!(!(low..=high).contains(&sicilian.get()));
        assert!(!(low..=high).contains(&ruy_lopez.get()));
        // ECO-only keys fall inside their code's range too.
        let b90 = OpeningKey::eco_only(190).unwrap();
        assert_eq!((b90.eco(), b90.opening()), ("B90".into(), None));
        assert!((low..=high).contains(&b90.get()));
    }

    #[test]
    fn parses_and_prints_eco_codes() {
        assert_eq!(parse_eco("A00"), Some(0));
        assert_eq!(parse_eco(" b90 "), Some(190));
        assert_eq!(parse_eco("E99"), Some(499));
        for bad in ["", "F00", "A0", "A000", "AB0", "9A0"] {
            assert_eq!(parse_eco(bad), None, "{bad}");
        }
        assert_eq!(eco_code(0).as_deref(), Some("A00"));
        assert_eq!(eco_code(499).as_deref(), Some("E99"));
        assert_eq!(eco_code(500), None);
        assert_eq!(OpeningKey::from_stored(0), None);
        assert_eq!(OpeningKey::from_stored(-1), None);
        assert_eq!(OpeningKey::from_stored(i64::from(u32::MAX)), None);
    }

    #[test]
    fn finds_keys_by_name() {
        let najdorf = keys_named_like("najdorf");
        assert!(najdorf.len() > 5, "{najdorf:?}");
        assert!(najdorf.windows(2).all(|pair| pair[0] < pair[1]));
        for key in &najdorf {
            assert!(key.opening().unwrap().name.contains("Najdorf"));
        }
        assert!(keys_named_like("no such opening").is_empty());
        assert_eq!(keys_named_like("").len(), table().by_key.len());
    }

    #[test]
    fn classifies_games_into_keys() {
        let najdorf = ucis("1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6");
        let key = classify_game_key(START_FEN, &najdorf).unwrap();
        assert_eq!(key.opening().unwrap().name, "Sicilian Defense: Najdorf Variation");
        assert_eq!(classify_game_key::<&str>(START_FEN, &[]), None);
        assert_eq!(classify_game_key(START_FEN, &["e1e8"]), None);
        assert_eq!(classify_game_key("not a fen", &["e2e4"]), None);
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
