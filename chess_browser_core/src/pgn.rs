use regex::Regex;
use smallvec::SmallVec;
use std::collections::HashSet;
use std::{
    cell::RefCell,
    fs::File,
    io::{BufReader, Read},
    ops::ControlFlow,
    path::Path,
    rc::Rc,
    sync::OnceLock,
};

use pgn_reader::{KnownOutcome, Nag, Outcome, RawComment, Reader, SanPlus, Skip, Visitor};

use super::board::BoardState;
use crate::annotation::{AnnotatedGame, AnnotatedMove, CommentTag};
use crate::types::{GameResult, GameTags};
use crate::{ChessBrowserError, Result};

pub(crate) type PieceKeys = SmallVec<[u64; 32]>;

pub(crate) struct GameMove {
    pub uci: String,
}

/// Position data computed by replaying moves from the initial position.
/// Built incrementally inside `MoveCollector` to avoid a second board replay.
pub(crate) struct ReplayData {
    pub initial_hash: u64,
    pub initial_piece_keys: PieceKeys,
    /// Per-move (hash, piece_keys) pairs, one entry per mainline move.
    pub positions: Vec<(u64, PieceKeys)>,
}

struct CollectedGame {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
}

fn map_outcome(outcome: Outcome) -> GameResult {
    match outcome {
        Outcome::Unknown => GameResult::Unknown,
        Outcome::Known(KnownOutcome::Draw) => GameResult::Draw,
        Outcome::Known(KnownOutcome::Decisive {
            winner: shakmaty::Color::White,
        }) => GameResult::WhiteWins,
        Outcome::Known(KnownOutcome::Decisive {
            winner: shakmaty::Color::Black,
        }) => GameResult::BlackWins,
    }
}

struct MoveNode {
    san: String,
    uci: String,
    nags: Vec<u8>,
    comment: Option<String>,
    tags: Vec<CommentTag>,
    variations: Vec<Vec<MoveNode>>,
}

fn parse_comment(text: &str) -> (String, Vec<CommentTag>) {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| Regex::new(r"\[\s*(%[A-Za-z][A-Za-z0-9_]*)\s+([^\]]*?)\s*\]").unwrap());
    let mut tags = Vec::new();
    let mut prose = String::with_capacity(text.len());
    let mut end = 0;
    for capture in re.captures_iter(text) {
        let m = capture.get(0).unwrap();
        prose.push_str(&text[end..m.start()]);
        tags.push(CommentTag::new(&capture[1], &capture[2]));
        end = m.end();
    }
    prose.push_str(&text[end..]);
    (prose.trim().to_string(), tags)
}

pub(crate) struct MoveCollector {
    board: Option<BoardState>,
    board_before_last_san: Option<BoardState>,
    variation_board_stack: Vec<BoardState>,
    variation_before_last_san_stack: Vec<Option<BoardState>>,
    game_result: Option<CollectedGame>,
    tags: GameTags,
    raw_tags: Vec<(String, String)>,
    outcome: Option<GameResult>,
    pub(crate) error: Option<String>,
    move_stack: Vec<Vec<MoveNode>>,
    initial_comment: Option<String>,
    initial_tags: Vec<CommentTag>,
    partial_comment_buffer: Vec<u8>,
    has_annotations: bool,
    clk_count: usize,
    clkc_count: usize,
    // D5: replay data built during the same SAN walk that creates UCI moves.
    // This eliminates the second `replay_game` pass that re-applied identical UCIs.
    replay_initial_hash: Option<u64>,
    replay_initial_keys: Option<PieceKeys>,
    replay_positions: Vec<(u64, PieceKeys)>,
}

#[derive(Default)]
pub(crate) struct VisitorTags {
    fen: Option<String>,
    game_tags: GameTags,
}

impl MoveCollector {
    pub(crate) fn new() -> Self {
        Self {
            board: None,
            board_before_last_san: None,
            variation_board_stack: Vec::new(),
            variation_before_last_san_stack: Vec::new(),
            game_result: None,
            tags: GameTags::default(),
            raw_tags: Vec::new(),
            outcome: None,
            error: None,
            move_stack: Vec::new(),
            initial_comment: None,
            initial_tags: Vec::new(),
            partial_comment_buffer: Vec::new(),
            has_annotations: false,
            clk_count: 0,
            clkc_count: 0,
            replay_initial_hash: None,
            replay_initial_keys: None,
            replay_positions: Vec::new(),
        }
    }

    fn attach_comment_parts(&mut self, prose: String, tags: Vec<CommentTag>) {
        self.has_annotations = true;
        for tag in &tags {
            match tag.key.as_str() {
                "%clk" => self.clk_count += 1,
                "%clkc" => self.clkc_count += 1,
                _ => {}
            }
        }
        if let Some(branch) = self.move_stack.last_mut() {
            if let Some(last_move) = branch.last_mut() {
                last_move.comment = (!prose.is_empty()).then_some(prose);
                last_move.tags = tags;
            } else {
                self.initial_comment = (!prose.is_empty()).then_some(prose);
                self.initial_tags = tags;
            }
        }
    }
}

fn move_node_to_annotated(node: &MoveNode) -> AnnotatedMove {
    AnnotatedMove {
        san: node.san.clone(),
        uci: node.uci.clone(),
        nags: crate::annotation::normalize_nags(node.nags.clone()),
        comment: node.comment.clone(),
        tags: node.tags.clone(),
        variations: node
            .variations
            .iter()
            .map(|v| v.iter().map(move_node_to_annotated).collect())
            .collect(),
    }
}

/// Maps one standard PGN roster tag onto [`GameTags`]. Unknown names are
/// ignored. Shared by every [`Visitor`] implementation below so the
/// name→field mapping exists exactly once.
fn apply_standard_tag(game_tags: &mut GameTags, name: &[u8], value: &str) {
    match name {
        b"White" => game_tags.white = Some(value.to_string()),
        b"Black" => game_tags.black = Some(value.to_string()),
        b"WhiteElo" => game_tags.white_elo = value.parse().ok(),
        b"BlackElo" => game_tags.black_elo = value.parse().ok(),
        b"Event" => game_tags.event = Some(value.to_string()),
        b"Site" => game_tags.site = Some(value.to_string()),
        b"Date" => game_tags.date = value.parse().ok(),
        b"Round" => game_tags.round = Some(value.to_string()),
        b"Result" => game_tags.result = value.parse().ok(),
        _ => {}
    }
}

/// Accepts a `FEN` tag value only when it parses as a legal position;
/// otherwise warns and falls back to the standard start position.
fn validated_fen(value: &str) -> Option<String> {
    match BoardState::new(Some(value)) {
        Ok(_) => Some(value.to_string()),
        Err(e) => {
            eprintln!(
                "Warning: invalid FEN tag '{value}': {e}, using standard start position"
            );
            None
        }
    }
}

impl Visitor for MoveCollector {
    type Tags = VisitorTags;
    type Movetext = ();
    type Output = Result<GameWithMoves>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        self.raw_tags = Vec::new();
        self.outcome = None;
        ControlFlow::Continue(VisitorTags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: pgn_reader::RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        // Non-UTF-8 bytes are replaced with U+FFFD here, so a non-UTF-8 tag
        // value is written back lossily on save.
        let value_str = String::from_utf8_lossy(value.as_bytes());

        self.raw_tags.push((
            String::from_utf8_lossy(name).into_owned(),
            value_str.clone().into_owned(),
        ));

        if name == b"FEN" {
            tags.fen = validated_fen(value_str.trim());
        } else {
            apply_standard_tag(&mut tags.game_tags, name, value_str.trim());
        }

        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let board = match BoardState::new(tags.fen.as_deref()) {
            Ok(pos) => pos,
            Err(e) => {
                self.error = Some(format!("Failed to initialize board from FEN: {e}"));
                return ControlFlow::Break(Err(ChessBrowserError::from(
                    self.error.clone().unwrap(),
                )));
            }
        };

        let initial_fen = board.fen();
        // Capture replay start before storing board.
        let initial_hash = board.hash();
        let initial_keys = board.piece_keys();
        self.replay_initial_hash = Some(initial_hash);
        self.replay_initial_keys = Some(initial_keys);
        self.replay_positions.clear();
        self.board = Some(board);
        self.tags = tags.game_tags;
        self.move_stack = vec![Vec::new()];
        self.variation_board_stack.clear();
        self.variation_before_last_san_stack.clear();
        self.initial_comment = None;
        self.initial_tags = Vec::new();
        self.partial_comment_buffer = Vec::new();
        self.has_annotations = false;

        self.game_result = Some(CollectedGame {
            moves: Vec::new(),
            initial_fen,
        });

        ControlFlow::Continue(())
    }

    fn san(
        &mut self,
        _movetext: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        let board = self.board.as_mut().unwrap();
        let game_result = self.game_result.as_mut().unwrap();

        self.board_before_last_san = Some(board.clone());

        let san_str = san_plus.san.to_string();
        let uci = match board.apply_san_with_uci(&san_str) {
            Ok(uci) => uci,
            Err(e) => {
                let msg = format!("Failed to apply move: {e}");
                self.error = Some(msg.clone());
                return ControlFlow::Break(Err(ChessBrowserError::from(msg)));
            }
        };

        // Only mainline moves belong to the stored game line and replay.
        let is_mainline = self.move_stack.len() == 1;
        if is_mainline {
            game_result.moves.push(GameMove { uci: uci.clone() });
        }
        if is_mainline {
            // Record position after the SAN for incremental index building.
            self.replay_positions
                .push((board.hash(), board.piece_keys()));
        }

        if let Some(branch) = self.move_stack.last_mut() {
            branch.push(MoveNode {
                san: san_str,
                uci,
                nags: Vec::new(),
                comment: None,
                tags: Vec::new(),
                variations: Vec::new(),
            });
        }

        ControlFlow::Continue(())
    }

    fn nag(&mut self, _movetext: &mut Self::Movetext, nag: Nag) -> ControlFlow<Self::Output> {
        self.has_annotations = true;
        if let Some(branch) = self.move_stack.last_mut()
            && let Some(last_move) = branch.last_mut()
        {
            last_move.nags.push(nag.0);
        }
        ControlFlow::Continue(())
    }

    fn partial_comment(
        &mut self,
        _movetext: &mut Self::Movetext,
        comment: RawComment<'_>,
    ) -> ControlFlow<Self::Output> {
        self.partial_comment_buffer
            .extend_from_slice(comment.as_bytes());
        ControlFlow::Continue(())
    }

    fn comment(
        &mut self,
        _movetext: &mut Self::Movetext,
        comment: RawComment<'_>,
    ) -> ControlFlow<Self::Output> {
        let mut full = std::mem::take(&mut self.partial_comment_buffer);
        full.extend_from_slice(comment.as_bytes());
        // Non-UTF-8 bytes are replaced with U+FFFD here, so a non-UTF-8
        // comment is written back lossily on save.
        let text = String::from_utf8_lossy(&full).into_owned();
        let (prose, tags) = parse_comment(&text);
        self.attach_comment_parts(prose, tags);
        ControlFlow::Continue(())
    }

    fn begin_variation(
        &mut self,
        _movetext: &mut Self::Movetext,
    ) -> ControlFlow<Self::Output, Skip> {
        self.has_annotations = true;

        let current_board = self.board.as_ref().unwrap().clone();
        self.variation_board_stack.push(current_board.clone());
        self.variation_before_last_san_stack
            .push(self.board_before_last_san.clone());

        // A variation is played from the position before the previous move.
        // Before the first move there is no previous move, so the variation
        // starts from the current (starting) position. Keeping a board in
        // place is required: the next `san` call relies on it.
        self.board = Some(self.board_before_last_san.clone().unwrap_or(current_board));

        self.move_stack.push(Vec::new());
        self.board_before_last_san = None;

        ControlFlow::Continue(Skip(false))
    }

    fn end_variation(&mut self, _movetext: &mut Self::Movetext) -> ControlFlow<Self::Output> {
        if self.move_stack.len() <= 1 {
            return ControlFlow::Continue(());
        }

        let variation_moves = self.move_stack.pop().unwrap();

        if let Some(restored) = self.variation_board_stack.pop() {
            self.board = Some(restored);
        }
        self.board_before_last_san = self.variation_before_last_san_stack.pop().flatten();

        if let Some(branch) = self.move_stack.last_mut()
            && let Some(last_move) = branch.last_mut()
            && !variation_moves.is_empty()
        {
            last_move.variations.push(variation_moves);
        }

        ControlFlow::Continue(())
    }

    fn outcome(
        &mut self,
        _movetext: &mut Self::Movetext,
        outcome: Outcome,
    ) -> ControlFlow<Self::Output> {
        self.outcome = Some(map_outcome(outcome));
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {
        if let Some(err) = self.error.take() {
            // Discard partial replay for failed game; next game reinits in begin_movetext.
            self.replay_initial_hash = None;
            self.replay_initial_keys = None;
            self.replay_positions.clear();
            Err(ChessBrowserError::from(err))
        } else {
            let result = self.game_result.take().unwrap();
            let annotations = if self.has_annotations {
                let tree_moves = if let Some(mainline) = self.move_stack.first() {
                    mainline.iter().map(move_node_to_annotated).collect()
                } else {
                    Vec::new()
                };
                Some(AnnotatedGame {
                    initial_comment: self.initial_comment.take(),
                    initial_tags: std::mem::take(&mut self.initial_tags),
                    moves: tree_moves,
                })
            } else {
                None
            };

            let tags = std::mem::take(&mut self.tags);
            let identity_hash = game_identity(
                &result.initial_fen,
                tags.white.as_deref().unwrap_or_default(),
                tags.black.as_deref().unwrap_or_default(),
                tags.date.and_then(|d| d.year),
                &result.moves,
            );

            let replay = ReplayData {
                initial_hash: self.replay_initial_hash.take().unwrap_or(0),
                initial_piece_keys: self.replay_initial_keys.take().unwrap_or_default(),
                positions: std::mem::take(&mut self.replay_positions),
            };

            Ok(GameWithMoves {
                moves: result.moves,
                initial_fen: result.initial_fen,
                tags,
                raw_tags: std::mem::take(&mut self.raw_tags),
                outcome: self.outcome.take(),
                annotations,
                clock_tag: if self.clk_count > self.clkc_count {
                    "clk"
                } else {
                    "clkc"
                }
                .to_string(),
                identity_hash,
                replay,
            })
        }
    }
}

pub(crate) struct GameWithMoves {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
    pub tags: GameTags,
    pub raw_tags: Vec<(String, String)>,
    pub outcome: Option<GameResult>,
    pub annotations: Option<AnnotatedGame>,
    pub clock_tag: String,
    pub identity_hash: u64,
    pub replay: ReplayData,
}

/// Parsed games plus per-game parse failures as `(section_index, message)`.
pub(crate) type GamesWithErrors = (Vec<GameWithMoves>, Vec<(usize, String)>);
/// Parsed summaries plus per-game parse failures as `(section_index, message)`.
pub(crate) type SummariesWithErrors = (Vec<GameSummary>, Vec<(usize, String)>);

pub(crate) fn collect_games_bytes(bytes: &[u8]) -> Result<GamesWithErrors> {
    collect_games_bytes_with_progress(bytes, |_completed, _total, _errors| Ok(()))
}

pub(crate) fn collect_games_bytes_with_progress<F>(
    bytes: &[u8],
    mut on_progress: F,
) -> Result<GamesWithErrors>
where
    F: FnMut(usize, usize, usize) -> Result<()>,
{
    let mut reader = Reader::new(bytes);
    let mut visitor = MoveCollector::new();
    let mut games = Vec::new();
    let mut errors = Vec::new();
    let mut section = 0usize;
    let total = count_game_sections(bytes);

    loop {
        let outcome = reader.read_game(&mut visitor);
        match outcome {
            Ok(None) => break,
            Ok(Some(Ok(game_with_moves))) => {
                games.push(game_with_moves);
                section += 1;
                on_progress(section, total, errors.len())?;
            }
            Ok(Some(Err(_))) => {
                let err_msg = visitor
                    .error
                    .take()
                    .unwrap_or_else(|| "unknown error".to_string());
                section += 1;
                errors.push((section, err_msg));
                on_progress(section, total, errors.len())?;
            }
            Err(e) => {
                return Err(e.into());
            }
        }
    }

    Ok((games, errors))
}

/// The data needed to render a PGN database list. This deliberately does not
/// construct UCI moves, annotations or piece indexes; it hashes only the
/// positions the opening classification looks at.
pub(crate) struct GameSummary {
    pub tags: GameTags,
    pub outcome: Option<GameResult>,
    pub moves: u32,
    pub opening: Option<crate::openings::OpeningKey>,
}

/// Movetext state of [`SummaryVisitor`]: the board, the main line's length
/// so far, and the last named position within the opening search depth (as
/// [`crate::openings::classify_hashes`] picks it).
struct SummaryMoves {
    board: BoardState,
    plies: u32,
    opening: Option<&'static crate::openings::Opening>,
}

#[derive(Default)]
struct SummaryTags {
    game_tags: GameTags,
    fen: Option<String>,
}

struct SummaryVisitor {
    outcome: Option<GameResult>,
    tags: GameTags,
}

impl Visitor for SummaryVisitor {
    type Tags = SummaryTags;
    type Movetext = SummaryMoves;
    type Output = Result<GameSummary>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        self.outcome = None;
        self.tags = GameTags::default();
        ControlFlow::Continue(SummaryTags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: pgn_reader::RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let value = String::from_utf8_lossy(value.as_bytes());
        if name == b"FEN" {
            tags.fen = Some(value.trim().to_string());
        } else {
            apply_standard_tag(&mut tags.game_tags, name, value.trim());
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        self.tags = tags.game_tags;
        match BoardState::new(tags.fen.as_deref()) {
            Ok(board) => ControlFlow::Continue(SummaryMoves {
                opening: crate::openings::lookup(&board),
                board,
                plies: 0,
            }),
            Err(error) => ControlFlow::Break(Err(ChessBrowserError::from(format!(
                "Failed to initialize board from FEN: {error}"
            )))),
        }
    }

    fn san(&mut self, moves: &mut Self::Movetext, san_plus: SanPlus) -> ControlFlow<Self::Output> {
        let san = san_plus.san.to_string();
        if let Err(error) = moves.board.apply_san_with_uci(&san) {
            return ControlFlow::Break(Err(ChessBrowserError::from(format!(
                "Failed to apply move: {error}"
            ))));
        }
        moves.plies += 1;
        if moves.plies as usize <= crate::openings::MAX_PLIES
            && let Some(opening) = crate::openings::lookup(&moves.board)
        {
            moves.opening = Some(opening);
        }
        ControlFlow::Continue(())
    }

    fn outcome(
        &mut self,
        _moves: &mut Self::Movetext,
        outcome: Outcome,
    ) -> ControlFlow<Self::Output> {
        self.outcome = Some(map_outcome(outcome));
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, moves: Self::Movetext) -> Self::Output {
        Ok(GameSummary {
            tags: self.tags.clone(),
            outcome: self.outcome,
            moves: moves.plies,
            opening: moves.opening.and_then(crate::openings::OpeningKey::of),
        })
    }
}

/// Collects only metadata and mainline move counts for a PGN list. Variations
/// are skipped by the default visitor implementation.
#[allow(dead_code)]
pub(crate) fn collect_game_summaries_bytes(bytes: &[u8]) -> Result<SummariesWithErrors> {
    let mut reader = Reader::new(bytes);
    let mut visitor = SummaryVisitor {
        outcome: None,
        tags: GameTags::default(),
    };
    let mut games = Vec::new();
    let mut errors = Vec::new();
    let mut section = 0usize;

    loop {
        let outcome = reader.read_game(&mut visitor);
        section += 1;
        match outcome {
            Ok(None) => break,
            Ok(Some(Ok(game))) => games.push(game),
            Ok(Some(Err(error))) => errors.push((section, error.to_string())),
            Err(error) => return Err(error.into()),
        }
    }

    Ok((games, errors))
}

/// P2: single-pass fused `game_starts` + `collect_game_summaries_bytes` over the
/// same `&[u8]` via a `Read` tee that feeds `SectionScanner` as `Reader` consumes
/// bytes. Saves one `O(n)` mem scan (0.3s/500 MB) vs two separate passes.
pub(crate) fn collect_summaries_and_starts(
    bytes: &[u8],
) -> Result<(Vec<usize>, SummariesWithErrors)> {
    let scanner = Rc::new(RefCell::new(SectionScanner::new()));
    let starts = Rc::new(RefCell::new(Vec::<usize>::new()));
    struct Tee<'a> {
        bytes: &'a [u8],
        pos: usize,
        scanner: Rc<RefCell<SectionScanner>>,
        starts: Rc<RefCell<Vec<usize>>>,
    }
    impl<'a> Read for Tee<'a> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.bytes.len() {
                return Ok(0);
            }
            let n = std::cmp::min(buf.len(), self.bytes.len() - self.pos);
            buf[..n].copy_from_slice(&self.bytes[self.pos..self.pos + n]);
            {
                let mut sc = self.scanner.borrow_mut();
                let mut st = self.starts.borrow_mut();
                sc.feed(&buf[..n], self.pos, &mut |off| st.push(off));
            }
            self.pos += n;
            Ok(n)
        }
    }
    let tee = Tee {
        bytes,
        pos: 0,
        scanner: Rc::clone(&scanner),
        starts: Rc::clone(&starts),
    };
    let mut reader = Reader::new(tee);
    let mut visitor = SummaryVisitor {
        outcome: None,
        tags: GameTags::default(),
    };
    let mut games = Vec::new();
    let mut errors = Vec::new();
    let mut section = 0usize;
    loop {
        let outcome = reader.read_game(&mut visitor);
        section += 1;
        match outcome {
            Ok(None) => break,
            Ok(Some(Ok(game))) => games.push(game),
            Ok(Some(Err(error))) => errors.push((section, error.to_string())),
            Err(error) => return Err(error.into()),
        }
    }
    {
        let mut sc = scanner.borrow_mut();
        let mut st = starts.borrow_mut();
        sc.finish(&mut |off| st.push(off));
        st.sort_unstable();
        Ok((st.clone(), (games, errors)))
    }
}

struct GameCounter {
    count: u64,
}

impl Visitor for GameCounter {
    type Tags = ();
    type Movetext = ();
    type Output = ();

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, _tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {
        self.count += 1;
    }
}

pub fn count_games(path: &Path) -> Result<u64> {
    let file = std::fs::File::open(path)?;
    let mut reader = Reader::new(file);
    let mut visitor = GameCounter { count: 0 };

    loop {
        match reader.read_game(&mut visitor) {
            Ok(None) => break,
            Ok(Some(())) => {}
            Err(e) => return Err(e.into()),
        }
    }

    Ok(visitor.count)
}

/// Lightweight visitor that computes only identity hashes without building
/// full `GameWithMoves`. Used for the `source_is_complete` fast path on
/// re-imports where most games are already present.
struct HashCollector {
    board: Option<BoardState>,
    white: String,
    black: String,
    date: Option<crate::types::GameDate>,
    fen: String,
    moves: Vec<String>,
}

impl HashCollector {
    fn new() -> Self {
        Self {
            board: None,
            white: String::new(),
            black: String::new(),
            date: None,
            fen: String::new(),
            moves: Vec::new(),
        }
    }
}

impl Visitor for HashCollector {
    type Tags = VisitorTags;
    type Movetext = ();
    type Output = Result<u64>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(VisitorTags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: pgn_reader::RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let value_str = String::from_utf8_lossy(value.as_bytes());
        if name == b"FEN" {
            tags.fen = validated_fen(value_str.trim());
        } else {
            apply_standard_tag(&mut tags.game_tags, name, value_str.trim());
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let board = match BoardState::new(tags.fen.as_deref()) {
            Ok(pos) => pos,
            Err(e) => {
                return ControlFlow::Break(Err(ChessBrowserError::from(format!(
                    "Failed to initialize board from FEN: {e}"
                ))));
            }
        };
        self.fen = board.fen();
        self.board = Some(board);
        self.white = tags.game_tags.white.unwrap_or_default();
        self.black = tags.game_tags.black.unwrap_or_default();
        self.date = tags.game_tags.date;
        self.moves.clear();
        ControlFlow::Continue(())
    }

    fn san(
        &mut self,
        _movetext: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        let board = self.board.as_mut().unwrap();
        let san_str = san_plus.san.to_string();
        match board.apply_san_with_uci(&san_str) {
            Ok(uci) => self.moves.push(uci),
            Err(e) => {
                return ControlFlow::Break(Err(ChessBrowserError::from(format!(
                    "Failed to apply move: {e}"
                ))));
            }
        }
        ControlFlow::Continue(())
    }

    fn begin_variation(
        &mut self,
        _movetext: &mut Self::Movetext,
    ) -> ControlFlow<Self::Output, Skip> {
        ControlFlow::Continue(Skip(true))
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {
        let game_moves: Vec<GameMove> = self.moves.drain(..).map(|u| GameMove { uci: u }).collect();
        Ok(game_identity(
            &self.fen,
            &self.white,
            &self.black,
            self.date.and_then(|d| d.year),
            &game_moves,
        ))
    }
}

pub(crate) fn collect_hashes_only_reader<R: Read>(reader: R) -> Result<HashSet<u64>> {
    let mut reader = Reader::new(BufReader::new(reader));
    let mut visitor = HashCollector::new();
    let mut hashes = HashSet::new();
    loop {
        match reader.read_game(&mut visitor) {
            Ok(None) => break,
            Ok(Some(Ok(hash))) => {
                hashes.insert(hash);
            }
            Ok(Some(Err(_))) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(hashes)
}

/// Identity hashes of every decodable game in a PGN file, streamed
/// (headers + SAN replay only — no games are built or persisted). Used by
/// the transfer fast path to decide whether a registered source is already
/// fully present in the destination database.
pub fn pgn_file_identity_hashes(path: &Path) -> Result<HashSet<u64>> {
    let file = File::open(path)?;
    collect_hashes_only_reader(BufReader::new(file))
}

pub(crate) fn hash_file(path: &Path) -> Result<u64> {
    use xxhash_rust::xxh3::Xxh3;

    let mut file = BufReader::new(File::open(path)?);
    let mut hasher = Xxh3::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.digest())
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(bytes)
}

/// Single-pass file hash + SectionScanner count (D4). Replaces `hash_file` +
/// `count_game_sections_reader` two separate opens with one 64 KiB loop.
#[allow(dead_code)]
pub(crate) fn hash_and_count_file(path: &Path) -> Result<(u64, u64)> {
    let mut file = File::open(path)?;
    hash_and_count_reader(&mut file)
}

pub fn hash_and_count_reader<R: Read>(mut reader: R) -> Result<(u64, u64)> {
    use xxhash_rust::xxh3::Xxh3;

    let mut hasher = Xxh3::new();
    let mut scanner = SectionScanner::new();
    let mut count = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    let mut base = 0usize;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        scanner.feed(&buffer[..n], base, &mut |_| count += 1);
        base += n;
    }
    scanner.finish(&mut |_| count += 1);
    Ok((hasher.digest(), count))
}

/// Single-pass file hash + section-start offsets. The same one streaming
/// read as [`hash_and_count_reader`], plus the byte offset where every game
/// section starts — the exact partition the parallel file parse needs
/// (section j occupies `[starts[j], starts[j+1])`).
pub(crate) fn hash_count_and_starts_reader<R: Read>(mut reader: R) -> Result<(u64, Vec<u64>)> {
    use xxhash_rust::xxh3::Xxh3;

    let mut hasher = Xxh3::new();
    let mut scanner = SectionScanner::new();
    let mut starts: Vec<u64> = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut base = 0usize;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        scanner.feed(&buffer[..n], base, &mut |offset| starts.push(offset as u64));
        base += n;
    }
    // `finish` may anchor a tagless head before every fed emission.
    scanner.finish(&mut |offset| starts.push(offset as u64));
    starts.sort_unstable();
    Ok((hasher.digest(), starts))
}

/// One worker's share of a parallel file parse: the parsed games plus
/// per-game parse failures as `(local 1-based section index, message)`.
pub(crate) type ParsedRange = (Vec<GameWithMoves>, Vec<(usize, String)>);

/// Parses a byte slice that contains whole game sections into
/// `(games, errors)`, with parse failures carrying 1-based *local* section
/// indices (callers rebase them onto the file's global section numbering).
/// Used by the parallel file parse over per-worker byte ranges.
pub(crate) fn parse_range_bytes(bytes: &[u8]) -> Result<ParsedRange> {
    let mut reader = Reader::new(bytes);
    let mut visitor = MoveCollector::new();
    let mut games = Vec::new();
    let mut errors = Vec::new();
    let mut section = 0usize;
    loop {
        match reader.read_game(&mut visitor) {
            Ok(None) => break,
            Ok(Some(Ok(game))) => {
                section += 1;
                games.push(game);
            }
            Ok(Some(Err(_))) => {
                section += 1;
                let err_msg = visitor
                    .error
                    .take()
                    .unwrap_or_else(|| "unknown error".to_string());
                errors.push((section, err_msg));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok((games, errors))
}

pub fn count_game_sections_reader<R: Read>(mut reader: R) -> Result<u64> {
    let mut scanner = SectionScanner::new();
    let mut count = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    let mut base = 0usize;
    loop {
        let bytes = reader.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        scanner.feed(&buffer[..bytes], base, &mut |_| count += 1);
        base += bytes;
    }
    scanner.finish(&mut |_| count += 1);
    Ok(count)
}

/// Finds the byte offset of the start of every game in a PGN file.
///
/// The offsets partition the file into per-game sections whose boundaries
/// mirror the `pgn-reader` parser exactly (verified by parity tests): a game
/// begins at a top-level `[` tag section, or at the first content byte after
/// a blank line (`\n\n`, allowing `\r`), or — for files with no tag sections
/// at all — at the first non-whitespace byte.
#[allow(dead_code)]
pub(crate) fn game_starts(bytes: &[u8]) -> Vec<usize> {
    let mut scanner = SectionScanner::new();
    let mut starts = Vec::new();
    scanner.feed(bytes, 0, &mut |offset| starts.push(offset));
    // `finish` may anchor a tagless head that precedes every other boundary.
    scanner.finish(&mut |offset| starts.push(offset));
    starts.sort_unstable();
    starts
}

/// Counts the number of game sections in `bytes` without allocating a Vec.
pub(crate) fn count_game_sections(bytes: &[u8]) -> usize {
    let mut scanner = SectionScanner::new();
    let mut count = 0usize;
    scanner.feed(bytes, 0, &mut |_| count += 1);
    scanner.finish(&mut |_| count += 1);
    count
}

/// Single-pass PGN section scanner shared by [`game_starts`],
/// [`count_game_sections`], and [`count_game_sections_reader`].
///
/// Sectioning rules (mirroring the `pgn-reader` parser):
/// - A top-level `[` (outside `{...}` comments, `%` line comments, and quoted
///   values) starts a new section. Consecutive tag pairs — possibly separated
///   by whitespace or `%` comments — belong to one section.
/// - A blank line (`\n\n` with only optional `\r` between) arms a separator;
///   the next byte that is neither `\n` nor `\r` starts a new section there.
///   Blank lines have no effect inside tag sections or comments, but they do
///   split inside parenthesized variations (matching the parser).
/// - Movetext before the first `[` (the fully or partially tagless head of a
///   file) is its own first section, anchored at its first move-like byte.
#[derive(Default)]
struct SectionScanner {
    state: ScanState,
    /// Backslash escape inside a quoted tag value.
    escaped: bool,
    /// Consuming consecutive tag pairs started by an emitted `[`.
    in_tag_section: bool,
    /// The current tag pair saw its closing `]`.
    tag_closed: bool,
    /// The previous byte was `\n` (or a `\r` directly following one).
    prev_newline: bool,
    /// Any byte has been fed; keeps the line-start initialization above from
    /// fabricating a blank-line separator before the first byte.
    consumed_any: bool,
    /// A blank-line separator was seen; the next content byte starts a game.
    pending_start: bool,
    /// Offset of the first emitted section boundary.
    first_emission: Option<usize>,
    /// Move-like byte seen before any section boundary: a tagless game heads
    /// the file and needs its own anchor.
    leading_movetext: Option<usize>,
}

#[derive(Clone, Copy, Default)]
enum ScanState {
    #[default]
    Free,
    Comment,
    PctComment,
    TagValue,
}

fn is_move_like(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'(' | b')' | b'$' | b'-' | b'.')
}

impl SectionScanner {
    fn new() -> Self {
        Self {
            // The start of the file counts as a line start so that a leading
            // `%` comment is recognized.
            prev_newline: true,
            ..Self::default()
        }
    }

    fn record_emission(&mut self, offset: usize, emit: &mut impl FnMut(usize)) {
        if self.first_emission.is_none() {
            self.first_emission = Some(offset);
        }
        emit(offset);
    }

    /// Feeds a chunk; `base` is the absolute offset of `chunk[0]`, so callers
    /// can stream arbitrarily large inputs. `emit` receives section start
    /// offsets in ascending file order.
    fn feed(&mut self, chunk: &[u8], base: usize, emit: &mut impl FnMut(usize)) {
        for (i, &byte) in chunk.iter().enumerate() {
            let offset = base + i;

            // A pending blank-line separator resolves at the first byte that
            // is not part of the newline run itself (including indentation
            // and `%` comments that follow the blank line).
            let mut emitted_here = false;
            if self.pending_start && byte != b'\n' && byte != b'\r' {
                self.pending_start = false;
                self.record_emission(offset, emit);
                emitted_here = true;
            }

            let was_newline = self.prev_newline;
            match self.state {
                ScanState::Comment => {
                    if byte == b'}' {
                        self.state = ScanState::Free;
                    }
                }
                ScanState::PctComment => {
                    if byte == b'\n' {
                        self.state = ScanState::Free;
                    }
                }
                ScanState::TagValue => {
                    if self.escaped {
                        self.escaped = false;
                    } else if byte == b'\\' {
                        self.escaped = true;
                    } else if byte == b'"' {
                        self.state = ScanState::Free;
                    }
                }
                ScanState::Free => {
                    // Once a tag pair closed, the first byte that cannot be
                    // part of the tag section's whitespace/comment gap ends
                    // the section. `%` comments continue the gap (pinned by
                    // the tag-after-%-comment test); `[` extends it with the
                    // next pair; whitespace keeps it open.
                    if self.in_tag_section
                        && self.tag_closed
                        && !matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'[' | b']')
                        && !(byte == b'%' && was_newline)
                    {
                        self.in_tag_section = false;
                        self.tag_closed = false;
                    }

                    if self.first_emission.is_none()
                        && !self.in_tag_section
                        && is_move_like(byte)
                        && self.leading_movetext.is_none()
                    {
                        self.leading_movetext = Some(offset);
                    }

                    match byte {
                        b'{' => self.state = ScanState::Comment,
                        b'%' if was_newline => self.state = ScanState::PctComment,
                        b'"' => self.state = ScanState::TagValue,
                        b'[' => {
                            if !self.in_tag_section {
                                if !emitted_here {
                                    self.record_emission(offset, emit);
                                }
                                self.in_tag_section = true;
                                self.tag_closed = false;
                            } else if self.tag_closed {
                                self.tag_closed = false;
                            }
                        }
                        b']' if self.in_tag_section => self.tag_closed = true,
                        b'\n' if self.consumed_any && !self.in_tag_section && was_newline => {
                            self.pending_start = true;
                        }
                        b' ' | b'\t' | b'\r' | b'\n' => {}
                        _ => {}
                    }
                }
            }

            self.prev_newline = match byte {
                b'\n' => true,
                b'\r' => was_newline,
                _ => false,
            };
            self.consumed_any = true;
        }
    }

    /// Applies end-of-input rules: movetext heading a file with no earlier
    /// boundary forms the first section.
    fn finish(&mut self, emit: &mut impl FnMut(usize)) {
        if let Some(offset) = self.leading_movetext {
            match self.first_emission {
                None => {
                    self.first_emission = Some(offset);
                    emit(offset);
                }
                Some(first) if offset < first => emit(offset),
                Some(_) => {}
            }
        }
    }
}

/// Game identity used for dedup: the starting position, the players, the
/// year, and the mainline moves. Two games are considered the same only when
/// all of these match, so identical games played by different people (or in
/// different years) are kept as separate games.
pub(crate) fn game_identity(
    initial_fen: &str,
    white: &str,
    black: &str,
    year: Option<u16>,
    moves: &[GameMove],
) -> u64 {
    use xxhash_rust::xxh3::Xxh3;
    let mut hasher = Xxh3::new();
    feed_field(&mut hasher, initial_fen.as_bytes());
    feed_field(&mut hasher, white.as_bytes());
    feed_field(&mut hasher, black.as_bytes());
    feed_field(
        &mut hasher,
        year.map(|y| format!("{y:04}"))
            .unwrap_or_default()
            .as_bytes(),
    );
    for m in moves {
        feed_field(&mut hasher, m.uci.as_bytes());
    }
    hasher.digest()
}

/// Same identity as [`game_identity`] but taking a plain list of UCI moves,
/// which is what a saved (re-edited) game provides.
pub(crate) fn game_identity_from_ucis(
    initial_fen: &str,
    white: &str,
    black: &str,
    year: Option<u16>,
    moves: &[impl AsRef<str>],
) -> u64 {
    use xxhash_rust::xxh3::Xxh3;
    let mut hasher = Xxh3::new();
    feed_field(&mut hasher, initial_fen.as_bytes());
    feed_field(&mut hasher, white.as_bytes());
    feed_field(&mut hasher, black.as_bytes());
    feed_field(
        &mut hasher,
        year.map(|y| format!("{y:04}"))
            .unwrap_or_default()
            .as_bytes(),
    );
    for m in moves {
        feed_field(&mut hasher, m.as_ref().as_bytes());
    }
    hasher.digest()
}

fn feed_field(hasher: &mut xxhash_rust::xxh3::Xxh3, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u32).to_le_bytes());
    hasher.update(bytes);
}

/// Replays UCI moves from the initial position, computing the Zobrist hash
/// and piece-square keys for every position. Kept for non-ingest callers
/// (e.g. tests); file ingest now reuses the `ReplayData` built inside
/// `MoveCollector` to avoid a second board walk.
#[allow(dead_code)]
pub(crate) fn replay_game(initial_fen: &str, ucis: &[GameMove]) -> Result<ReplayData> {
    let mut board = BoardState::new(Some(initial_fen))?;
    let initial_hash = board.hash();
    let initial_piece_keys = board.piece_keys();
    let mut positions = Vec::with_capacity(ucis.len());
    for mv in ucis {
        board.apply_uci(&mv.uci)?;
        positions.push((board.hash(), board.piece_keys()));
    }
    Ok(ReplayData {
        initial_hash,
        initial_piece_keys,
        positions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::GameDate;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn write_pgn(content: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("test_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn test_count_games() {
        let pgn = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "0-1"]

1. d4 d5 0-1
"#;
        let path = write_pgn(pgn);
        assert_eq!(count_games(&path).unwrap(), 2);
    }

    #[test]
    fn test_count_games_empty() {
        let path = write_pgn("");
        assert_eq!(count_games(&path).unwrap(), 0);
    }

    #[test]
    fn test_round_trip_all_tags() {
        let pgn = r#"[Event "Test Event"]
[Site "Test Site"]
[Date "2023.05.14"]
[Round "1"]
[White "Player White"]
[Black "Player Black"]
[WhiteElo "2500"]
[BlackElo "2400"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.event.as_deref(), Some("Test Event"));
        assert_eq!(g.tags.site.as_deref(), Some("Test Site"));
        assert_eq!(
            g.tags.date,
            Some(GameDate {
                year: Some(2023),
                month: Some(5),
                day: Some(14)
            })
        );
        assert_eq!(g.tags.round.as_deref(), Some("1"));
        assert_eq!(g.tags.white.as_deref(), Some("Player White"));
        assert_eq!(g.tags.black.as_deref(), Some("Player Black"));
        assert_eq!(g.tags.white_elo, Some(2500));
        assert_eq!(g.tags.black_elo, Some(2400));
        assert_eq!(g.tags.result, Some(GameResult::WhiteWins));
    }

    #[test]
    fn test_round_trip_missing_tags() {
        let pgn = r#"[Event "Minimal"]
[Date "2023.??.??"]
[White "Only White"]
[Result "1/2-1/2"]

1. d4 d5 1/2-1/2
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.event.as_deref(), Some("Minimal"));
        assert_eq!(g.tags.white.as_deref(), Some("Only White"));
        assert_eq!(g.tags.black, None);
        assert_eq!(g.tags.white_elo, None);
        assert_eq!(g.tags.black_elo, None);
        assert_eq!(g.tags.site, None);
        assert_eq!(g.tags.round, None);
        assert_eq!(
            g.tags.date,
            Some(GameDate {
                year: Some(2023),
                month: None,
                day: None
            })
        );
        assert_eq!(g.tags.result, Some(GameResult::Draw));
    }

    #[test]
    fn test_round_trip_tag_trimming() {
        let pgn = r#"[White "  Spaced Name  "]
[Black "NoSpaces"]
[WhiteElo "  2000  "]
[Result "  1-0  "]

1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.white.as_deref(), Some("Spaced Name"));
        assert_eq!(g.tags.black.as_deref(), Some("NoSpaces"));
        assert_eq!(g.tags.white_elo, Some(2000));
        assert_eq!(g.tags.result, Some(GameResult::WhiteWins));
    }

    #[test]
    fn test_no_annotations() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        assert!(g.annotations.is_none());
    }

    #[test]
    fn test_nag_only() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4! e5? 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves.len(), 2);
        assert_eq!(ann.moves[0].nags, vec![1]);
        assert_eq!(ann.moves[1].nags, vec![2]);
    }

    #[test]
    fn test_multiple_nags() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4! $42 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].nags, vec![1, 42]);
    }

    #[test]
    fn test_nag_conflict_roundtrip() {
        // Conflicting NAGs on one move are imported with the exact same set —
        // never dropped, merged, or "picked one" — then survive a serde
        // round-trip byte for byte (dedup + ascending sort only).
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 $2 $3 e5 $2 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();

        assert_eq!(ann.moves[0].nags, vec![2, 3]);
        assert_eq!(ann.moves[1].nags, vec![2]);
        let set: std::collections::HashSet<u8> = ann.moves[0].nags.iter().copied().collect();
        assert_eq!(set, std::collections::HashSet::from([2, 3]));

        let json = serde_json::to_string(ann).unwrap();
        let decoded: AnnotatedGame = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.moves[0].nags, vec![2, 3]);

        assert_eq!(ann.normalized().moves[0].nags, vec![2, 3]);

        // A suffix symbol plus a conflicting $n token both survive (no
        // collapsing into the combined glyph `!?`).
        let pgn2 = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4! $2 e5 1-0
"#;
        let path2 = write_pgn(pgn2);
        let (games2, errors2) = collect_games_bytes(&std::fs::read(&path2).unwrap()).unwrap();
        assert_eq!(errors2.len(), 0);
        let ann2 = games2[0].annotations.as_ref().unwrap();
        assert_eq!(ann2.moves[0].nags, vec![1, 2]);

        // Duplicates collapse to one.
        let pgn3 = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 $2 $2 e5 1-0
"#;
        let path3 = write_pgn(pgn3);
        let (games3, errors3) = collect_games_bytes(&std::fs::read(&path3).unwrap()).unwrap();
        assert_eq!(errors3.len(), 0);
        let ann3 = games3[0].annotations.as_ref().unwrap();
        assert_eq!(ann3.moves[0].nags, vec![2]);

        // Unsorted input is stored sorted ascending.
        let pgn4 = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 $3 $1 e5 1-0
"#;
        let path4 = write_pgn(pgn4);
        let (games4, errors4) = collect_games_bytes(&std::fs::read(&path4).unwrap()).unwrap();
        assert_eq!(errors4.len(), 0);
        let ann4 = games4[0].annotations.as_ref().unwrap();
        assert_eq!(ann4.moves[0].nags, vec![1, 3]);
    }

    #[test]
    fn test_block_comment() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 {good move} e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].comment.as_deref(), Some("good move"));
        assert!(ann.moves[1].comment.is_none());
    }

    #[test]
    fn test_internal_comment_tags_are_structured() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 {human text [%eval #-9] [%clk 0:05:03.3] [%csl Ra3,Ga4] [%cal Gc2c3] [%clkc 1:02:03.45] [%timestamp 23]} e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let comment = games[0].annotations.as_ref().unwrap().moves[0]
            .comment
            .as_deref();
        assert_eq!(comment, Some("human text"));
        let tags = &games[0].annotations.as_ref().unwrap().moves[0].tags;
        assert_eq!(tags.len(), 6);
        assert_eq!(tags[0], CommentTag::new("%eval", "#-9"));
        assert_eq!(tags[1], CommentTag::new("%clk", "0:05:03.3"));
        assert_eq!(tags[4], CommentTag::new("%clkc", "1:02:03.45"));
        assert_eq!(tags[5], CommentTag::new("%timestamp", "23"));
    }

    #[test]
    fn test_pre_game_comment() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

{An interesting game} 1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.initial_comment.as_deref(), Some("An interesting game"));
    }

    #[test]
    fn test_pre_game_comment_tags_are_structured() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

{opening [%eval 0.32,18]} 1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let annotations = games[0].annotations.as_ref().unwrap();
        assert_eq!(annotations.initial_comment.as_deref(), Some("opening"));
        assert_eq!(
            annotations.initial_tags,
            vec![CommentTag::new("%eval", "0.32,18")]
        );
    }

    #[test]
    fn test_simple_variation() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 d5) e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].variations.len(), 1);
        let var = &ann.moves[0].variations[0];
        assert_eq!(var.len(), 2);
        assert_eq!(var[0].san, "d4");
        assert_eq!(var[1].san, "d5");
    }

    #[test]
    fn test_variation_moves_not_in_mainline() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 d5) e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        assert_eq!(g.moves.len(), 2);
        assert_eq!(g.moves[0].uci, "e2e4");
        assert_eq!(g.moves[1].uci, "e7e5");
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].variations.len(), 1);
    }

    #[test]
    fn test_variation_with_annotations() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4! {solid} d5) e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        let var = &ann.moves[0].variations[0];
        assert_eq!(var[0].nags, vec![1]);
        assert_eq!(var[0].comment.as_deref(), Some("solid"));
    }

    #[test]
    fn test_nested_variation() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 (1.c4!)) e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        let var1 = &ann.moves[0].variations[0];
        assert_eq!(var1[0].san, "d4");
        assert_eq!(var1[0].variations.len(), 1);
        let var2 = &var1[0].variations[0];
        assert_eq!(var2.len(), 1);
        assert_eq!(var2[0].san, "c4");
        assert_eq!(var2[0].nags, vec![1]);
    }

    #[test]
    fn test_comment_and_nag() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4! {great move} e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].nags, vec![1]);
        assert_eq!(ann.moves[0].comment.as_deref(), Some("great move"));
    }

    #[test]
    fn test_variation_before_first_move_does_not_crash() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

(1.d4) 1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.moves.len(), 2);
        assert_eq!(g.moves[0].uci, "e2e4");
        assert_eq!(g.moves[1].uci, "e7e5");
    }

    #[test]
    fn test_multiple_variations() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4) (1.Nf3) e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        let g = &games[0];
        let ann = g.annotations.as_ref().unwrap();
        assert_eq!(ann.moves[0].variations.len(), 2);
        assert_eq!(ann.moves[0].variations[0][0].san, "d4");
        assert_eq!(ann.moves[0].variations[1][0].san, "Nf3");
    }

    #[test]
    fn test_sibling_variations_restore_parent_context() {
        let pgn = r#"1. d4 (1. e4 e5 2. Nf3 (2. Nc3 Nc6) 2... g6) (1. c4 e6 2. Nf3 d5) 1... Nf6 2. Nf3 *"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].moves.len(), 3);

        let annotations = games[0].annotations.as_ref().unwrap();
        assert_eq!(annotations.moves[0].variations.len(), 2);
        assert_eq!(annotations.moves[0].variations[0][0].san, "e4");
        assert_eq!(annotations.moves[0].variations[1][0].san, "c4");
    }

    #[test]
    fn test_chess960_twic_fen_imports() {
        let pgn = r#"[Event "TWIC 960"]
[White "A"]
[Black "B"]
[Result "*"]
[FEN "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1"]

1. c4 c5 2. Nf3 *
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(
            g.initial_fen,
            "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1"
        );
        assert_eq!(g.moves.len(), 3);
        assert_eq!(g.moves[0].uci, "c2c4");
        assert_eq!(g.moves[1].uci, "c7c5");
        assert_eq!(g.moves[2].uci, "e1f3");
    }

    #[test]
    fn test_chess960_castle_imports_and_replays() {
        let pgn = r#"[Event "TWIC 960 castle"]
[White "A"]
[Black "B"]
[Result "1-0"]
[FEN "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1"]

1. O-O 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.moves.len(), 1);
        assert_eq!(g.moves[0].uci, "b1d1");

        let mut board = super::super::board::BoardState::new(Some(&g.initial_fen)).unwrap();
        for m in &g.moves {
            assert_eq!(board.san_for_uci(&m.uci).unwrap(), "O-O");
            board.apply_uci(&m.uci).unwrap();
        }
    }

    #[test]
    fn test_annotation_serde_roundtrip() {
        let game = AnnotatedGame {
            initial_comment: Some("start".into()),
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "e4".into(),
                    uci: "e2e4".into(),
                    nags: vec![1],
                    comment: Some("good".into()),
                    tags: vec![],
                    variations: vec![vec![AnnotatedMove {
                        san: "d4".into(),
                        uci: "d2d4".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    }]],
                },
                AnnotatedMove {
                    san: "e5".into(),
                    uci: "e7e5".into(),
                    nags: vec![2, 42],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        };
        let json = serde_json::to_string(&game).unwrap();
        let decoded: AnnotatedGame = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.initial_comment.as_deref(), Some("start"));
        assert!(decoded.initial_tags.is_empty());
        assert_eq!(decoded.moves.len(), 2);
        assert_eq!(decoded.moves[0].nags, vec![1]);
        assert_eq!(decoded.moves[0].comment.as_deref(), Some("good"));
        assert_eq!(decoded.moves[0].variations.len(), 1);
        assert_eq!(decoded.moves[0].variations[0][0].san, "d4");
        assert_eq!(decoded.moves[1].nags, vec![2, 42]);

        let old_json = r#"{"initial_comment":"legacy","moves":[]}"#;
        let legacy: AnnotatedGame = serde_json::from_str(old_json).unwrap();
        assert_eq!(legacy.initial_comment.as_deref(), Some("legacy"));
        assert!(legacy.initial_tags.is_empty());
    }

    #[test]
    fn test_game_starts_empty() {
        assert!(game_starts(b"").is_empty());
    }

    #[test]
    fn test_game_starts_basic() {
        let pgn = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "0-1"]

1. d4 d5 0-1
"#;
        let starts = game_starts(pgn.as_bytes());
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0], pgn.find("[Event \"A\"]").unwrap());
        assert_eq!(starts[1], pgn.find("[Event \"B\"]").unwrap());
    }

    /// The scanner must agree with the `pgn-reader` parser on where games
    /// begin, including the ambiguous tagless cases: a game ends at a blank
    /// line (`\n\n`, `\r` tolerated), at a top-level `[`, or at EOF — never
    /// merely because an outcome token appeared, and even inside variations.
    #[test]
    fn test_section_scan_matches_parser_on_ambiguous_fixtures() {
        let fixtures: &[(&str, &str, usize)] = &[
            (
                "tagged/tagless/tagged",
                "[Event \"A\"]\n\n1. e4 e5 *\n\n1. d4 d5 *\n\n[Event \"B\"]\n\n1. c4 c5 *\n",
                3,
            ),
            (
                "tagless without outcome at EOF",
                "[Event \"A\"]\n\n1. e4 e5 *\n\n1. d4 d5\n",
                2,
            ),
            (
                "tagless without outcome before tags",
                "[Event \"A\"]\n\n1. e4 e5 *\n\n1. d4 d5\n\n[Event \"B\"]\n\n1. c4 c5 *\n",
                3,
            ),
            (
                "tagless first",
                "1. e4 e5 *\n\n[Event \"B\"]\n\n1. d4 d5 *\n",
                2,
            ),
            (
                "outcome inside variation does not split",
                "[Event \"A\"]\n\n(1. f3 1-0) 1. e4 e5 *\n\n[Event \"B\"]\n\n1. d4 d5 *\n",
                2,
            ),
            (
                "outcome inside comment does not split",
                "[Event \"A\"]\n\n{1-0} 1. e4 e5 *\n\n[Event \"B\"]\n\n1. d4 d5 *\n",
                2,
            ),
            (
                "single newline does not split",
                "1. e4 e5 *\n1. d4 d5 *\n",
                1,
            ),
            ("blank line splits", "1. e4 e5 *\n\n1. d4 d5 *\n", 2),
            (
                "crlf blank line splits",
                "1. e4 e5 *\r\n\r\n1. d4 d5 *\n",
                2,
            ),
            ("cr between newlines splits", "1. e4 *\n\r\n1. d4 *\n", 2),
            (
                "spaces-only line does not split",
                "1. e4 *\n   \n1. d4 *\n",
                1,
            ),
            (
                "tab-only line does not split",
                "1. e4 *\n\t\t\n1. d4 *\n",
                1,
            ),
            (
                "space between newlines does not split",
                "1. e4 *\n \n 1. d4 *\n",
                1,
            ),
            (
                "comment line does not split",
                "1. e4 e5 *\n{c}\n1. d4 d5 *\n",
                1,
            ),
            ("triple newline splits once", "1. e4 *\n\n\n\n1. d4 *\n", 2),
            (
                "blank line after outcome then indentation",
                "1. e4 *\n\n   1. d4 *\n",
                2,
            ),
            (
                "blank lines split inside variations",
                "1. e4 (\n\nf4 f5\n\n) e5 *\n\n[White \"z\"]\n1. d4 *\n",
                4,
            ),
            (
                "blank inside tag section does not split",
                "[Event \"A\"]\n\n[White \"x\"]\n[Black \"y\"]\n\n1. e4 *\n",
                1,
            ),
            (
                "tags without moves stay one section",
                "[Event \"A\"]\n\n[White \"x\"]\n",
                1,
            ),
            ("trailing blank adds no section", "1. e4 *\n\n", 1),
            (
                "blank then pct comment starts new section",
                "1. e4 *\n\n% note\n1. d4 *\n",
                2,
            ),
        ];
        for (name, pgn, expected) in fixtures {
            let bytes = pgn.as_bytes();
            let summaries = collect_game_summaries_bytes(bytes).unwrap();
            let parsed = summaries.0.len() + summaries.1.len();
            assert_eq!(
                parsed, *expected,
                "{name}: parser sections ({parsed}) diverge from pinned count"
            );
            let starts = game_starts(bytes);
            assert_eq!(
                starts.len(),
                parsed,
                "{name}: scanned {}/{} offsets {:?}",
                starts.len(),
                parsed,
                starts
            );
            assert_eq!(
                count_game_sections(bytes),
                parsed,
                "{name}: byte counter diverges"
            );
            assert_eq!(
                count_game_sections_reader(std::io::Cursor::new(bytes)).unwrap(),
                parsed as u64,
                "{name}: streaming counter diverges"
            );
        }
    }

    #[test]
    fn test_game_starts_blank_line_offsets() {
        let pgn = "1. e4 e5 *\n\n1. d4 d5 *\n";
        let starts = game_starts(pgn.as_bytes());
        assert_eq!(starts, vec![0, pgn.find("1. d4").unwrap()]);

        let pct = "1. e4 *\n\n% note\n1. d4 *\n";
        let starts = game_starts(pct.as_bytes());
        assert_eq!(starts, vec![0, pct.find("% note").unwrap()]);
    }

    #[test]
    fn test_game_starts_tagless_game() {
        let pgn = "\n  1. e4 e5 *\n";
        assert_eq!(game_starts(pgn.as_bytes()), vec![3]);
    }

    #[test]
    fn test_game_starts_ignores_comments_and_quotes() {
        let pgn = r#"[Event "A { not a tag [section"]
[White "A"]
[Black "B"]
[Result "*"]

{ a comment with [Event "fake"] inside }
1. e4 { line [White "x"] } e5 *
% line comment [Event "also fake"]
[Event "B"]
[White "C"]
[Black "D"]
[Result "*"]

1. d4 d5 *
"#;
        let starts = game_starts(pgn.as_bytes());
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0], pgn.find("[Event \"A { not a tag").unwrap());
        assert_eq!(starts[1], pgn.find("[Event \"B\"]").unwrap());
    }

    #[test]
    fn test_game_starts_same_line_tags() {
        let pgn = r#"[Event "A"] [White "A"] [Black "B"] [Result "*"]
1. e4 e5 *
[Event "B"]
[White "C"]
[Black "D"]
[Result "*"]
1. d4 d5 *
"#;
        let starts = game_starts(pgn.as_bytes());
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0], pgn.find("[Event \"A\"]").unwrap());
        assert_eq!(starts[1], pgn.find("[Event \"B\"]").unwrap());
    }

    #[test]
    fn test_game_starts_tag_after_pct_comment() {
        let pgn = "% leading comment\n[Event \"A\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n1. e4 e5 *\n";
        let starts = game_starts(pgn.as_bytes());
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0], pgn.find("[Event \"A\"]").unwrap());
    }

    #[test]
    fn test_raw_tags_and_outcome_captured() {
        let pgn = r#"[Event "A"]
[Round " 3 "]
[White "Player"]
[Black "Player 2"]
[Result "1-0"]
[CustomTag "x"]

1. e4 e5 2. Nf3 Nc6 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty());
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.outcome, Some(GameResult::WhiteWins));
        assert_eq!(
            g.raw_tags,
            vec![
                ("Event".to_string(), "A".to_string()),
                ("Round".to_string(), " 3 ".to_string()),
                ("White".to_string(), "Player".to_string()),
                ("Black".to_string(), "Player 2".to_string()),
                ("Result".to_string(), "1-0".to_string()),
                ("CustomTag".to_string(), "x".to_string()),
            ]
        );
    }

    #[test]
    fn test_outcome_unknown_maps_to_unknown_result() {
        let pgn = "[Event \"A\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n1. e4 e5 *\n";
        let path = write_pgn(pgn);
        let (games, errors) = collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty());
        assert_eq!(games[0].outcome, Some(GameResult::Unknown));
    }
}
