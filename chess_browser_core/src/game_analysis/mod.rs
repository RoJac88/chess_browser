//! Automatic game analysis and annotation ("server analysis" in the spirit
//! of lichess / chess.com), driven by any UCI engine.
//!
//! Pipeline for one game:
//!
//! 1. [`opening_report`] walks the mainline through a reference database
//!    (any [`OpeningReference`]): the last move whose resulting position is
//!    still known (*last book move*), the first move leaving the reference
//!    (*novelty*, NAG 146), the moves previously played there and a few
//!    notable games that reached the last book position. The strongest of
//!    them is shown in full as a variation branching off at the novelty,
//!    credited on its last move.
//! 2. [`analyze_game`] searches every mainline position once at a fixed
//!    depth with MultiPV 2 (via any [`PositionSearcher`]), judges each move
//!    from the mover's win-percentage loss (`?!` `?` `??`), recognises only
//!    moves and sound sacrifices (`!` `!!`, see [`classify`]) and computes
//!    lichess-style accuracy. Book moves are never judged.
//! 3. [`apply_game_analysis`] merges the result into an existing annotation
//!    tree without clobbering user work: `%eval` tags are replaced, NAGs
//!    and best-line variations are only added where none exist, and
//!    comments are appended once.
//!
//! The result ([`GameAnalysis`]) is plain data, so a frontend can merge it
//! into a live editor buffer while the backend persists the same merge.

pub mod classify;

use std::future::Future;

use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color as SideColor, Move, Position as _};

pub use classify::MoveJudgement;
use classify::{Assessment, MoveFeatures, Score};

use crate::annotation::{AnnotatedGame, AnnotatedMove, CommentTag, normalize_nags};
use crate::board::BoardState;
use crate::database::ReferenceGame;
use crate::uci::{SearchError, SearchResult, UciLine};

/// NAG 146: theoretical novelty (`N`).
pub const NOVELTY_NAG: u8 = 146;
/// Comment-tag key of engine evaluations (`[%eval 0.17,18]`).
pub const EVAL_TAG: &str = "%eval";
/// Number of continuation moves listed at a novelty.
const KNOWN_MOVES_LISTED: usize = 3;
/// Number of notable games cited at the last book move.
const NOTABLE_GAMES_CITED: usize = 3;
/// Notable games are only searched among at most this many games reaching
/// the last book position: beyond it the line is too general to be worth
/// citing and the rating scan gets expensive.
const NOTABLE_GAMES_MAX_CANDIDATES: usize = 50_000;

// ---------------------------------------------------------------------------
// Public data model
// ---------------------------------------------------------------------------

/// Engine evaluation, white-positive.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type,
)]
pub struct EvalScore {
    pub cp: Option<i32>,
    pub mate: Option<i32>,
}

impl EvalScore {
    /// `%eval` tag value: `0.17,18` / `#-3,18` (score, depth).
    pub fn tag_value(self, depth: u32) -> Option<String> {
        let score = match (self.mate, self.cp) {
            (Some(mate), _) => format!("#{mate}"),
            (None, Some(cp)) => format!("{:.2}", f64::from(cp) / 100.0),
            (None, None) => return None,
        };
        Some(format!("{score},{depth}"))
    }

    /// Short human form used in comments: `+0.25`, `-1.30`, `#3`, `#-2`.
    pub fn display(self) -> String {
        match (self.mate, self.cp) {
            (Some(mate), _) => format!("#{mate}"),
            (None, Some(cp)) => format!("{:+.2}", f64::from(cp) / 100.0),
            (None, None) => "?".into(),
        }
    }
}

/// A move previously played in a reference position.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct KnownMove {
    pub uci: String,
    pub san: String,
    #[specta(type = specta_typescript::Number)]
    pub games: u64,
}

/// What the reference database knows about the analysed opening.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OpeningReport {
    /// Mainline index (0-based ply) of the last move whose resulting
    /// position occurs in the reference database.
    pub last_book_ply: Option<u32>,
    /// Games in the reference reaching the position after the last book move.
    #[specta(type = Option<specta_typescript::Number>)]
    pub book_games: Option<u64>,
    /// Mainline index of the first move leaving the reference database.
    pub novelty_ply: Option<u32>,
    /// Moves previously played in the novelty's position.
    pub known_moves: Vec<KnownMove>,
    /// Strongest games that reached the last book position.
    pub notable_games: Vec<ReferenceGame>,
}

/// Analysis of one mainline move.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlyAnalysis {
    /// The analysed move (guards merges against a changed mainline).
    pub uci: String,
    /// Evaluation of the position after the move, `None` once the game is
    /// over (mate / stalemate) or when the engine reported no score.
    pub eval: Option<EvalScore>,
    pub depth: u32,
    pub judgement: Option<MoveJudgement>,
    /// Theoretical novelty (NAG 146).
    pub novelty: bool,
    /// Text to append to the move's comment.
    pub comment: Option<String>,
    /// Engine line (UCI, from the position *before* the move) to add as a
    /// variation: set for inaccuracies, mistakes and blunders.
    pub best_line: Vec<String>,
    /// Rest of a notable reference game (UCI, from the position *before*
    /// the move) to add as a variation: set at the novelty.
    #[serde(default)]
    pub reference_line: Vec<String>,
    /// Credit of `reference_line` (`White – Black, Event Year, 1-0`),
    /// commented on its last move.
    #[serde(default)]
    pub reference_credit: Option<String>,
}

/// Per-side totals of an analysis.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct SideSummary {
    pub inaccuracies: u32,
    pub mistakes: u32,
    pub blunders: u32,
    pub good: u32,
    pub brilliant: u32,
    /// Lichess-style accuracy in percent; `None` without moves.
    pub accuracy: Option<f64>,
}

/// Complete analysis of one game's mainline.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GameAnalysis {
    pub initial_fen: String,
    pub engine: String,
    pub depth: u32,
    pub plies: Vec<PlyAnalysis>,
    pub white: SideSummary,
    pub black: SideSummary,
    pub opening: Option<OpeningReport>,
}

impl GameAnalysis {
    /// `White: 1 inaccuracy, 2 mistakes · Black: no errors` style summary.
    pub fn summary_line(&self) -> String {
        fn side(name: &str, s: &SideSummary) -> String {
            let mut parts = Vec::new();
            let mut push = |n: u32, one: &str, many: &str| {
                if n > 0 {
                    parts.push(format!("{n} {}", if n == 1 { one } else { many }));
                }
            };
            push(s.blunders, "blunder", "blunders");
            push(s.mistakes, "mistake", "mistakes");
            push(s.inaccuracies, "inaccuracy", "inaccuracies");
            let errors = if parts.is_empty() {
                "no errors".to_string()
            } else {
                parts.join(", ")
            };
            match s.accuracy {
                Some(acc) => format!("{name} {acc:.0}% ({errors})"),
                None => format!("{name} ({errors})"),
            }
        }
        format!("{} · {}", side("White", &self.white), side("Black", &self.black))
    }
}

/// Tunables of one analysis run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisOptions {
    /// Search depth for every mainline position.
    pub depth: u32,
    /// Depth of the "is this move obvious?" probe run on `!`/`!!`
    /// candidates: a move the engine already prefers this shallow is
    /// considered natural.
    pub natural_depth: u32,
    /// Maximum plies of the best-line variation added at errors.
    pub variation_plies: usize,
}

impl AnalysisOptions {
    pub fn with_depth(depth: u32) -> Self {
        let depth = depth.max(1);
        Self {
            depth,
            natural_depth: (depth / 3).clamp(1, 6),
            variation_plies: 10,
        }
    }
}

/// Why an analysis stopped early.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalysisError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnalysisError::Cancelled => f.write_str("The analysis was cancelled."),
            AnalysisError::Failed(message) => f.write_str(message),
        }
    }
}

impl From<SearchError> for AnalysisError {
    fn from(e: SearchError) -> Self {
        match e {
            SearchError::Cancelled => AnalysisError::Cancelled,
            SearchError::Failed(message) => AnalysisError::Failed(message),
        }
    }
}

impl From<crate::ChessBrowserError> for AnalysisError {
    fn from(e: crate::ChessBrowserError) -> Self {
        match e {
            crate::ChessBrowserError::Cancelled => AnalysisError::Cancelled,
            other => AnalysisError::Failed(other.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// Abstractions over the engine and the reference database
// ---------------------------------------------------------------------------

/// Bounded fixed-depth search of one position. MultiPV must be at least 2
/// for only-move detection (with 1 the analysis still works, minus `!`).
pub trait PositionSearcher {
    fn search(
        &mut self,
        fen: &str,
        depth: u32,
    ) -> impl Future<Output = Result<SearchResult, SearchError>>;
}

/// [`PositionSearcher`] over a live UCI engine with a cancel flag.
pub struct EngineSearcher<'a> {
    pub engine: &'a mut crate::uci::UciEngine,
    pub cancel: &'a std::sync::atomic::AtomicBool,
}

impl PositionSearcher for EngineSearcher<'_> {
    async fn search(&mut self, fen: &str, depth: u32) -> Result<SearchResult, SearchError> {
        self.engine.search(fen, depth, self.cancel).await
    }
}

/// Read access to a reference ("book") database.
pub trait OpeningReference {
    /// Number of reference games reaching `fen`.
    fn position_games(&mut self, fen: &str) -> crate::Result<u64>;
    /// Continuations played from `fen`, most frequent first.
    fn known_moves(&mut self, fen: &str, limit: usize) -> crate::Result<Vec<KnownMove>>;
    /// Strongest reference games reaching `fen`; `None` when too many games
    /// reach it for a citation to be meaningful.
    fn notable_games(&mut self, fen: &str, limit: usize) -> crate::Result<Option<Vec<ReferenceGame>>>;
}

/// [`OpeningReference`] over a chess_browser database's exact position
/// index. `exclude` drops the analysed game itself when it lives in the
/// reference database (otherwise its every position would be "known").
pub struct DatabaseReference<'a> {
    db: &'a crate::Database,
    exclude: Option<u32>,
    deleted: std::collections::HashSet<u32>,
    cancel: Option<&'a std::sync::atomic::AtomicBool>,
}

impl<'a> DatabaseReference<'a> {
    pub fn new(
        db: &'a crate::Database,
        exclude: Option<u32>,
        cancel: Option<&'a std::sync::atomic::AtomicBool>,
    ) -> crate::Result<Self> {
        Ok(Self {
            db,
            exclude,
            deleted: db.deleted_game_ids()?,
            cancel,
        })
    }

    fn ids(&self, fen: &str) -> crate::Result<Vec<u32>> {
        let mut ids = self.db.position_game_ids(fen, self.cancel)?;
        ids.retain(|id| Some(*id) != self.exclude && !self.deleted.contains(id));
        Ok(ids)
    }
}

impl OpeningReference for DatabaseReference<'_> {
    fn position_games(&mut self, fen: &str) -> crate::Result<u64> {
        Ok(self.ids(fen)?.len() as u64)
    }

    fn known_moves(&mut self, fen: &str, limit: usize) -> crate::Result<Vec<KnownMove>> {
        let stats = self
            .db
            .book_position_stats_with_cancel(fen, limit + 1, self.cancel)?;
        Ok(stats
            .moves
            .into_iter()
            .map(|m| KnownMove {
                uci: m.uci,
                san: m.san,
                games: m.games,
            })
            .collect())
    }

    fn notable_games(&mut self, fen: &str, limit: usize) -> crate::Result<Option<Vec<ReferenceGame>>> {
        let ids = self.ids(fen)?;
        if ids.len() > NOTABLE_GAMES_MAX_CANDIDATES {
            return Ok(None);
        }
        self.db.notable_games(fen, &ids, limit, self.cancel).map(Some)
    }
}

// ---------------------------------------------------------------------------
// Mainline replay
// ---------------------------------------------------------------------------

/// The analysed mainline: every position and the moves between them.
struct Mainline {
    positions: Vec<Chess>,
    fens: Vec<String>,
    moves: Vec<Move>,
    ucis: Vec<String>,
}

fn parse_position(fen: &str) -> crate::Result<(Chess, CastlingMode)> {
    let fen: Fen = fen.parse()?;
    let setup = fen.clone().into_setup();
    let mode = CastlingMode::detect(&setup);
    Ok((fen.into_position(mode)?, mode))
}

fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, shakmaty::EnPassantMode::Legal).to_string()
}

impl Mainline {
    /// Replays `moves` from `initial_fen`, stopping at the first move that
    /// cannot be played.
    fn replay(initial_fen: &str, moves: &[String]) -> crate::Result<Self> {
        let (start, _) = parse_position(initial_fen)?;
        let mut positions = vec![start.clone()];
        let mut fens = vec![fen_of(&start)];
        let mut played = Vec::with_capacity(moves.len());
        let mut ucis = Vec::with_capacity(moves.len());
        let mut pos = start;
        for uci in moves {
            let Ok(parsed) = uci.parse::<UciMove>() else { break };
            let Ok(m) = parsed.to_move(&pos) else { break };
            pos.play_unchecked(m);
            positions.push(pos.clone());
            fens.push(fen_of(&pos));
            played.push(m);
            ucis.push(uci.clone());
        }
        Ok(Self {
            positions,
            fens,
            moves: played,
            ucis,
        })
    }
}

// ---------------------------------------------------------------------------
// Opening report
// ---------------------------------------------------------------------------

/// Walks the mainline through the reference database. Returns `None` when
/// the starting position is unknown to the reference (custom setups) or the
/// whole game is known (it is probably in the reference itself).
pub fn opening_report(
    initial_fen: &str,
    moves: &[String],
    reference: &mut impl OpeningReference,
) -> crate::Result<Option<OpeningReport>> {
    let line = Mainline::replay(initial_fen, moves)?;
    if line.moves.is_empty() || reference.position_games(&line.fens[0])? == 0 {
        return Ok(None);
    }
    let mut last_book: Option<(usize, u64)> = None;
    let mut novelty = None;
    for ply in 0..line.moves.len() {
        let games = reference.position_games(&line.fens[ply + 1])?;
        if games == 0 {
            novelty = Some(ply);
            break;
        }
        last_book = Some((ply, games));
    }
    let Some(novelty_ply) = novelty else {
        return Ok(None);
    };

    let mut report = OpeningReport {
        last_book_ply: last_book.map(|(ply, _)| ply as u32),
        book_games: last_book.map(|(_, games)| games),
        novelty_ply: Some(novelty_ply as u32),
        ..OpeningReport::default()
    };
    let played = &line.ucis[novelty_ply];
    report.known_moves = reference
        .known_moves(&line.fens[novelty_ply], KNOWN_MOVES_LISTED + 1)?
        .into_iter()
        .filter(|m| &m.uci != played)
        .take(KNOWN_MOVES_LISTED)
        .collect();
    if let Some((ply, _)) = last_book {
        report.notable_games = reference
            .notable_games(&line.fens[ply + 1], NOTABLE_GAMES_CITED)?
            .unwrap_or_default();
    }
    Ok(Some(report))
}

// ---------------------------------------------------------------------------
// Engine analysis
// ---------------------------------------------------------------------------

/// One searched line, mover's point of view.
#[derive(Clone, Debug)]
struct Line {
    score: Score,
    pv: Vec<String>,
}

/// Evaluation of one mainline position.
#[derive(Clone, Debug)]
enum PositionEval {
    /// The side to move is checkmated.
    Mated,
    /// Stalemate or another drawn terminal position.
    Drawn,
    Searched { depth: u32, lines: Vec<Line> },
}

impl PositionEval {
    fn from_search(result: SearchResult, white_to_move: bool) -> Self {
        let lines = result
            .lines
            .into_iter()
            .filter_map(|line: UciLine| {
                let white = match (line.score_mate, line.score_cp) {
                    (Some(0), _) => return None,
                    (Some(mate), _) => Score::Mate(mate),
                    (None, Some(cp)) => Score::Cp(cp),
                    (None, None) => return None,
                };
                let score = if white_to_move { white } else { white.negate() };
                (!line.uci_pv.is_empty()).then_some(Line {
                    score,
                    pv: line.uci_pv,
                })
            })
            .collect();
        PositionEval::Searched {
            depth: result.depth,
            lines,
        }
    }

    fn lines(&self) -> &[Line] {
        match self {
            PositionEval::Searched { lines, .. } => lines,
            _ => &[],
        }
    }

    /// Win percentage for the side to move.
    fn win_percent(&self) -> Option<f64> {
        match self {
            PositionEval::Mated => Some(0.0),
            PositionEval::Drawn => Some(50.0),
            PositionEval::Searched { lines, .. } => lines.first().map(|l| l.score.win_percent()),
        }
    }

    /// White-positive evaluation for `%eval` tags.
    fn eval_score(&self, white_to_move: bool) -> Option<EvalScore> {
        match self {
            PositionEval::Drawn => Some(EvalScore {
                cp: Some(0),
                mate: None,
            }),
            PositionEval::Mated => None,
            PositionEval::Searched { lines, .. } => lines.first().map(|line| {
                let white = if white_to_move {
                    line.score
                } else {
                    line.score.negate()
                };
                match white {
                    Score::Cp(cp) => EvalScore {
                        cp: Some(cp),
                        mate: None,
                    },
                    Score::Mate(m) => EvalScore {
                        cp: None,
                        mate: Some(m),
                    },
                }
            }),
        }
    }

    fn depth(&self) -> u32 {
        match self {
            PositionEval::Searched { depth, .. } => *depth,
            _ => 0,
        }
    }
}

fn evaluate_terminal(pos: &Chess) -> Option<PositionEval> {
    if !pos.legal_moves().is_empty() && !pos.is_insufficient_material() {
        return None;
    }
    Some(if pos.is_checkmate() {
        PositionEval::Mated
    } else {
        PositionEval::Drawn
    })
}

/// Compares the played move with the engine's choice in `before`.
fn assess(before: &PositionEval, after: &PositionEval, played: &str) -> Option<Assessment> {
    let lines = before.lines();
    let best = lines.first()?;
    let played_is_best = best.pv.first().is_some_and(|m| m == played);
    // Prefer the played move's own multipv line: it was searched in the same
    // tree as the best move, so the comparison is free of horizon noise.
    let played_value = match lines.iter().find(|l| l.pv.first().is_some_and(|m| m == played)) {
        Some(line) => line.score.win_percent(),
        None => 100.0 - after.win_percent()?,
    };
    let still_mating = match lines.iter().find(|l| l.pv.first().is_some_and(|m| m == played)) {
        Some(line) => line.score.is_winning_mate(),
        None => match after {
            PositionEval::Mated => true,
            PositionEval::Searched { lines, .. } => lines
                .first()
                .is_some_and(|l| matches!(l.score, Score::Mate(m) if m < 0)),
            PositionEval::Drawn => false,
        },
    };
    Some(Assessment {
        best: best.score.win_percent(),
        played: played_value,
        second: lines.get(1).map(|l| l.score.win_percent()),
        played_is_best,
        lost_mate: best.score.is_winning_mate() && !still_mating,
    })
}

fn error_comment(
    judgement: MoveJudgement,
    lost_mate: bool,
    before_eval: Option<EvalScore>,
    after_eval: Option<EvalScore>,
    best_san: Option<&str>,
    mated_next: bool,
) -> String {
    let label = match judgement {
        MoveJudgement::Blunder => "Blunder",
        MoveJudgement::Mistake => "Mistake",
        _ => "Inaccuracy",
    };
    let reason = if mated_next {
        "Checkmate is now unavoidable".to_string()
    } else if lost_mate {
        "Lost forced checkmate sequence".to_string()
    } else {
        label.to_string()
    };
    let mut text = match (before_eval, after_eval) {
        (Some(b), Some(a)) => format!("({} → {}) {reason}.", b.display(), a.display()),
        _ => format!("{reason}."),
    };
    if let Some(best) = best_san {
        text.push_str(&format!(" {best} was best."));
    }
    text
}

/// Analyses every mainline move of a game. `on_progress(done, total)` is
/// called after each searched position. The reference report, when given,
/// marks book moves (never judged) and contributes the opening comments.
pub async fn analyze_game<S: PositionSearcher>(
    searcher: &mut S,
    initial_fen: &str,
    moves: &[String],
    options: AnalysisOptions,
    engine_name: &str,
    opening: Option<OpeningReport>,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<GameAnalysis, AnalysisError> {
    let line = Mainline::replay(initial_fen, moves)?;
    let total = line.positions.len() as u32;

    // 1. One search per position (terminal positions need none).
    let mut evals = Vec::with_capacity(line.positions.len());
    for (i, pos) in line.positions.iter().enumerate() {
        let eval = match evaluate_terminal(pos) {
            Some(terminal) => terminal,
            None => {
                let result = searcher.search(&line.fens[i], options.depth).await?;
                PositionEval::from_search(result, pos.turn() == SideColor::White)
            }
        };
        evals.push(eval);
        on_progress(i as u32 + 1, total);
    }

    // 2. Judge every move.
    let last_book = opening.as_ref().and_then(|o| o.last_book_ply).map(|p| p as usize);
    let novelty = opening.as_ref().and_then(|o| o.novelty_ply).map(|p| p as usize);
    // The strongest notable game that continues past the last book
    // position: shown in full as a variation at the novelty.
    let featured = match (&opening, novelty) {
        (Some(report), Some(ply)) if last_book.map(|l| l + 1) == Some(ply) => report
            .notable_games
            .iter()
            .position(|g| g.continuation.first().is_some_and(|m| *m != line.ucis[ply])),
        _ => None,
    };
    let mut plies = Vec::with_capacity(line.moves.len());
    let mut white = SideSummary::default();
    let mut black = SideSummary::default();
    for ply in 0..line.moves.len() {
        let white_moves = line.positions[ply].turn() == SideColor::White;
        let before = &evals[ply];
        let after = &evals[ply + 1];
        let in_book = last_book.is_some_and(|last| ply <= last);
        let eval_after = after.eval_score(!white_moves);
        let mut judgement = None;
        let mut comment_parts: Vec<String> = Vec::new();
        let mut best_line = Vec::new();

        if !in_book && let Some(assessment) = assess(before, after, &line.ucis[ply]) {
            if let Some(error) = classify::error_judgement(&assessment) {
                judgement = Some(error);
                let best = &before.lines()[0];
                best_line = best.pv.iter().take(options.variation_plies).cloned().collect();
                let best_san = crate::uci::pv_to_san(&line.fens[ply], &best.pv[..1]);
                let mated_next = matches!(
                    after,
                    PositionEval::Searched { lines, .. }
                        if lines.first().is_some_and(|l| l.score.is_winning_mate())
                ) && !matches!(best.score, Score::Mate(m) if m < 0);
                comment_parts.push(error_comment(
                    error,
                    assessment.lost_mate,
                    before.eval_score(white_moves),
                    eval_after,
                    best_san.first().map(String::as_str),
                    mated_next,
                ));
            } else {
                let previous = ply.checked_sub(1).map(|p| &line.moves[p]);
                let features: MoveFeatures =
                    classify::move_features(&line.positions[ply], &line.moves[ply], previous);
                let candidate = classify::praise_candidate(&assessment, &features);
                if candidate.any() {
                    let probe = searcher.search(&line.fens[ply], options.natural_depth).await?;
                    let hard = probe
                        .lines
                        .first()
                        .and_then(|l| l.uci_pv.first())
                        .is_none_or(|m| m != &line.ucis[ply]);
                    judgement = classify::praise_judgement(candidate, &features, hard);
                    match judgement {
                        Some(MoveJudgement::Brilliant) => {
                            comment_parts.push("Brilliant: a sound sacrifice.".into())
                        }
                        Some(MoveJudgement::Good) => comment_parts.push("Only move.".into()),
                        _ => {}
                    }
                }
            }
        }

        if let Some(report) = &opening {
            if last_book == Some(ply) {
                let mut text = match report.book_games {
                    Some(1) => "Last book move (1 reference game).".to_string(),
                    Some(n) => format!("Last book move ({n} reference games)."),
                    None => "Last book move.".to_string(),
                };
                let cited: Vec<String> = report
                    .notable_games
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| Some(*i) != featured)
                    .map(|(_, g)| g.citation())
                    .collect();
                if !cited.is_empty() {
                    let label = if featured.is_some() {
                        "Other notable games"
                    } else {
                        "Notable games"
                    };
                    text.push_str(&format!(" {label}: {}.", cited.join("; ")));
                }
                comment_parts.insert(0, text);
            }
            if novelty == Some(ply) {
                let mut text = "Novelty.".to_string();
                if !report.known_moves.is_empty() {
                    let known: Vec<String> = report
                        .known_moves
                        .iter()
                        .map(|m| format!("{} ({})", m.san, m.games))
                        .collect();
                    text.push_str(&format!(" Previously played: {}.", known.join(", ")));
                }
                comment_parts.insert(0, text);
            }
        }

        let side = if white_moves { &mut white } else { &mut black };
        match judgement {
            Some(MoveJudgement::Blunder) => side.blunders += 1,
            Some(MoveJudgement::Mistake) => side.mistakes += 1,
            Some(MoveJudgement::Inaccuracy) => side.inaccuracies += 1,
            Some(MoveJudgement::Good) => side.good += 1,
            Some(MoveJudgement::Brilliant) => side.brilliant += 1,
            None => {}
        }

        let reference = (novelty == Some(ply))
            .then(|| featured.and_then(|i| opening.as_ref().map(|o| &o.notable_games[i])))
            .flatten();

        plies.push(PlyAnalysis {
            reference_line: reference.map(|g| g.continuation.clone()).unwrap_or_default(),
            reference_credit: reference.map(ReferenceGame::citation),
            uci: line.ucis[ply].clone(),
            eval: eval_after,
            depth: after.depth(),
            judgement,
            novelty: novelty == Some(ply),
            comment: (!comment_parts.is_empty()).then(|| comment_parts.join(" ")),
            best_line,
        });
    }

    // 3. Accuracy from the white win percentage of every position.
    let white_wp: Vec<f64> = evals
        .iter()
        .zip(&line.positions)
        .map(|(eval, pos)| {
            let wp = eval.win_percent().unwrap_or(50.0);
            if pos.turn() == SideColor::White { wp } else { 100.0 - wp }
        })
        .collect();
    let white_first = line.positions[0].turn() == SideColor::White;
    let (white_acc, black_acc) = classify::game_accuracy(&white_wp, white_first);
    white.accuracy = white_acc.map(|a| (a * 10.0).round() / 10.0);
    black.accuracy = black_acc.map(|a| (a * 10.0).round() / 10.0);

    Ok(GameAnalysis {
        initial_fen: line.fens[0].clone(),
        engine: engine_name.to_string(),
        depth: options.depth,
        plies,
        white,
        black,
        opening,
    })
}

// ---------------------------------------------------------------------------
// Merge into an annotation tree
// ---------------------------------------------------------------------------

/// Board + side + castling + en passant: the FEN fields that identify a
/// position regardless of move counters.
fn fen_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Merges `analysis` into `game` (whose mainline starts at `initial_fen`)
/// and returns the annotated copy. Stops at the first mainline move that
/// differs from the analysed one, so a game edited since the analysis
/// started is annotated only as far as it still matches.
///
/// Non-destructive: user NAGs and variations win, existing comments are
/// kept (the analysis text is appended once), only `%eval` tags are
/// replaced. Re-applying the same analysis is a no-op.
pub fn apply_game_analysis(
    game: &AnnotatedGame,
    initial_fen: &str,
    analysis: &GameAnalysis,
) -> crate::Result<AnnotatedGame> {
    let mut out = game.clone();
    if fen_key(initial_fen) != fen_key(&analysis.initial_fen) {
        return Err(crate::ChessBrowserError::Other(
            "The game's starting position changed since it was analysed.".into(),
        ));
    }
    let mut board = BoardState::new(Some(initial_fen))?;
    for (mv, ply) in out.moves.iter_mut().zip(&analysis.plies) {
        if mv.uci != ply.uci {
            break;
        }
        if let Some(value) = ply.eval.and_then(|e| e.tag_value(ply.depth)) {
            mv.tags.retain(|t| t.key != EVAL_TAG);
            mv.tags.push(CommentTag::new(EVAL_TAG, value));
        }
        if let Some(judgement) = ply.judgement
            && !mv.nags.iter().any(|n| (1..=6).contains(n))
        {
            mv.nags.push(judgement.nag());
        }
        if ply.novelty && !mv.nags.contains(&NOVELTY_NAG) {
            mv.nags.push(NOVELTY_NAG);
        }
        mv.nags = normalize_nags(std::mem::take(&mut mv.nags));
        if let Some(text) = &ply.comment {
            mv.comment = match mv.comment.take() {
                Some(existing) if existing.contains(text.as_str()) => Some(existing),
                Some(existing) if existing.trim().is_empty() => Some(text.clone()),
                Some(existing) => Some(format!("{} {text}", existing.trim_end())),
                None => Some(text.clone()),
            };
        }
        if let Some(first) = ply.best_line.first()
            && first != &mv.uci
            && !mv
                .variations
                .iter()
                .any(|v| v.first().is_some_and(|m| &m.uci == first))
        {
            let variation = annotated_line(&board, &ply.best_line);
            if !variation.is_empty() {
                mv.variations.push(variation);
            }
        }
        // The featured reference game, credited on its last move; skipped
        // when that exact line is already there (re-applied analysis).
        if !ply.reference_line.is_empty()
            && ply.reference_line.first() != Some(&mv.uci)
            && !mv.variations.iter().any(|v| {
                v.len() == ply.reference_line.len()
                    && v.iter().zip(&ply.reference_line).all(|(m, uci)| &m.uci == uci)
            })
        {
            let mut variation = annotated_line(&board, &ply.reference_line);
            if let (Some(last), Some(credit)) = (variation.last_mut(), &ply.reference_credit) {
                last.comment = Some(credit.clone());
            }
            if !variation.is_empty() {
                mv.variations.push(variation);
            }
        }
        board.apply_uci(&mv.uci)?;
    }
    Ok(out)
}

/// Plain annotated moves for a UCI line played from `board`, stopping at
/// the first unplayable move.
fn annotated_line(board: &BoardState, ucis: &[String]) -> Vec<AnnotatedMove> {
    let mut board = board.clone();
    let mut out = Vec::new();
    for uci in ucis {
        let Ok(san) = board.san_for_uci(uci) else { break };
        if board.apply_uci(uci).is_err() {
            break;
        }
        out.push(AnnotatedMove {
            san,
            uci: uci.clone(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        });
    }
    out
}

#[cfg(test)]
mod tests;
