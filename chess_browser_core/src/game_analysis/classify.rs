//! Pure move-quality heuristics: win-percentage model, error judgements,
//! "only move" / sacrifice detection and lichess-style accuracy.
//!
//! Everything here works on scores *from the mover's point of view* and is
//! free of engine I/O, so it is unit-testable with hand-made evaluations.

use shakmaty::{Chess, Move, Position as _, Role};

use crate::see::{material_gain, see_loss};

/// Win-percentage drop (mover's view) at which a move is an inaccuracy,
/// a mistake and a blunder. Same scale as lichess' winning-chances
/// judgements (0.1 / 0.2 / 0.3 on its [-1, 1] scale = 5 / 10 / 15 here).
pub(crate) const INACCURACY_DROP: f64 = 5.0;
pub(crate) const MISTAKE_DROP: f64 = 10.0;
pub(crate) const BLUNDER_DROP: f64 = 15.0;

/// Minimum win-percentage gap between the best and the second-best move for
/// the best one to count as an "only move": every alternative is at least a
/// blunder.
pub(crate) const ONLY_MOVE_GAP: f64 = BLUNDER_DROP;
/// An only move is not interesting when the alternatives still keep the
/// mover clearly winning (the outcome does not hinge on it)...
pub(crate) const ONLY_MOVE_MAX_SECOND: f64 = 80.0;
/// ...or when even the best move leaves the mover clearly worse.
pub(crate) const ONLY_MOVE_MIN_BEST: f64 = 40.0;
/// Net material (centipawns) the mover must give up for a move to count as
/// a sacrifice. Above a pawn and just under the exchange (R for B = 170).
pub(crate) const SACRIFICE_MIN_CP: i32 = 150;
/// A sacrifice is only brilliant when the mover is at least equal after it.
pub(crate) const BRILLIANT_MIN_WIN: f64 = 50.0;
/// ...and when the quieter alternatives were not already crushing.
pub(crate) const BRILLIANT_MAX_SECOND: f64 = 97.0;
/// Net material a simple capture must win to make the move "obvious".
pub(crate) const OBVIOUS_GAIN_CP: i32 = 100;
/// Capture-sequence depth used for the material-swing estimates.
const MATERIAL_DEPTH: u8 = 4;

/// Engine score from the point of view of the side it is reported for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Score {
    Cp(i32),
    /// Mate in `n` moves: positive = this side mates, negative = gets mated.
    /// Never zero (a mated position is terminal and never searched).
    Mate(i32),
}

impl Score {
    pub(crate) fn negate(self) -> Score {
        match self {
            Score::Cp(cp) => Score::Cp(-cp),
            Score::Mate(m) => Score::Mate(-m),
        }
    }

    /// Lichess win-percentage model: `50 + 50 * (2 / (1 + e^(-0.00368208 *
    /// cp)) - 1)` with cp clamped to ±1000; forced mates are 100 / 0.
    pub(crate) fn win_percent(self) -> f64 {
        match self {
            Score::Cp(cp) => {
                let cp = f64::from(cp.clamp(-1000, 1000));
                50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * cp).exp()) - 1.0)
            }
            Score::Mate(m) if m > 0 => 100.0,
            Score::Mate(_) => 0.0,
        }
    }

    pub(crate) fn is_winning_mate(self) -> bool {
        matches!(self, Score::Mate(m) if m > 0)
    }
}

/// Judgement attached to a mainline move.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type,
)]
#[serde(rename_all = "camelCase")]
pub enum MoveJudgement {
    Brilliant,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl MoveJudgement {
    /// Standard PGN NAG: `!!` 3, `!` 1, `?!` 6, `?` 2, `??` 4.
    pub fn nag(self) -> u8 {
        match self {
            MoveJudgement::Brilliant => 3,
            MoveJudgement::Good => 1,
            MoveJudgement::Inaccuracy => 6,
            MoveJudgement::Mistake => 2,
            MoveJudgement::Blunder => 4,
        }
    }

    pub fn is_error(self) -> bool {
        matches!(
            self,
            MoveJudgement::Inaccuracy | MoveJudgement::Mistake | MoveJudgement::Blunder
        )
    }
}

/// How the played move compares with the engine's choice, all in the
/// mover's win percentage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Assessment {
    /// Value of the engine's best move.
    pub best: f64,
    /// Value of the move actually played.
    pub played: f64,
    /// Value of the engine's second choice, when it reported one.
    pub second: Option<f64>,
    /// The played move is the engine's first choice.
    pub played_is_best: bool,
    /// The mover had a forced mate before the move and no longer has one.
    pub lost_mate: bool,
}

impl Assessment {
    /// Win-percentage the move threw away (never negative).
    pub fn loss(&self) -> f64 {
        if self.played_is_best {
            0.0
        } else {
            (self.best - self.played).max(0.0)
        }
    }
}

/// Error judgement from the win-percentage loss. A lost forced mate is at
/// least an inaccuracy even when the position stays overwhelming.
pub(crate) fn error_judgement(a: &Assessment) -> Option<MoveJudgement> {
    let loss = a.loss();
    if loss >= BLUNDER_DROP {
        Some(MoveJudgement::Blunder)
    } else if loss >= MISTAKE_DROP {
        Some(MoveJudgement::Mistake)
    } else if loss >= INACCURACY_DROP || a.lost_mate {
        Some(MoveJudgement::Inaccuracy)
    } else {
        None
    }
}

/// Static facts about the played move, used to tell a hard-to-find move from
/// a natural or forced one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MoveFeatures {
    pub legal_moves: usize,
    pub in_check: bool,
    pub is_capture: bool,
    pub gives_check: bool,
    /// Captures back on the square where the opponent just captured.
    pub is_recapture: bool,
    /// Net material won outright by this capture (victim minus what the
    /// opponent wins back on the square), when positive.
    pub simple_gain: i32,
    /// Material (cp) the mover offers beyond what it already had hanging:
    /// what the opponent can win by captures after the move, minus what it
    /// could win before it (null-move baseline), minus what the move itself
    /// captured.
    pub sacrifice: i32,
}

impl MoveFeatures {
    /// Natural moves never earn a `!`: the only legal move, simple
    /// recaptures, grabbing material that is simply hanging, and check
    /// evasions with almost no choice.
    pub fn is_natural(&self) -> bool {
        self.legal_moves <= 1
            || self.is_recapture
            || self.simple_gain >= OBVIOUS_GAIN_CP
            || (self.in_check && self.legal_moves <= 3)
    }

    pub fn is_sacrifice(&self) -> bool {
        self.sacrifice >= SACRIFICE_MIN_CP
    }

    /// Neither capture nor check: the kind of move engines find and humans
    /// overlook (prophylaxis, quiet defence, zwischenzug set-ups).
    pub fn is_quiet(&self) -> bool {
        !self.is_capture && !self.gives_check
    }
}

pub(crate) fn role_value(role: Role) -> i32 {
    match role {
        Role::Pawn => 100,
        Role::Knight => 320,
        Role::Bishop => 330,
        Role::Rook => 500,
        Role::Queen => 900,
        Role::King => 0,
    }
}

/// Computes [`MoveFeatures`] for `mv` played from `before`; `previous` is
/// the move that led to `before`, if any.
pub(crate) fn move_features(before: &Chess, mv: &Move, previous: Option<&Move>) -> MoveFeatures {
    let legal_moves = before.legal_moves().len();
    let in_check = before.is_check();
    let captured = mv.capture().map_or(0, role_value)
        + mv.promotion().map_or(0, |role| role_value(role) - role_value(Role::Pawn));
    let is_recapture = matches!(
        (previous, mv.capture()),
        (Some(prev), Some(_)) if prev.is_capture() && prev.to() == mv.to()
    );

    let mut after = before.clone();
    after.play_unchecked(*mv);
    let gives_check = after.is_check();

    let simple_gain = if mv.is_capture() {
        captured - see_loss(after.board(), mv.to(), after.turn())
    } else {
        0
    };

    // What the opponent can grab after the move vs what it could already
    // grab had we passed. A null move is illegal in check, where every
    // reply is forced anyway: the baseline is then zero.
    let offered = material_gain(&after, MATERIAL_DEPTH);
    let baseline = if in_check {
        0
    } else {
        before
            .clone()
            .swap_turn()
            .map(|passed| material_gain(&passed, MATERIAL_DEPTH))
            .unwrap_or(0)
    };
    let sacrifice = offered - baseline - captured;

    MoveFeatures {
        legal_moves,
        in_check,
        is_capture: mv.is_capture(),
        gives_check,
        is_recapture,
        simple_gain,
        sacrifice,
    }
}

/// Positive judgement candidates, before the "hard to find" test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PraiseCandidate {
    /// Every alternative is clearly worse and the outcome hinges on it.
    pub only_move: bool,
    /// A sound sacrifice by the engine's best move.
    pub brilliant: bool,
}

impl PraiseCandidate {
    pub fn any(&self) -> bool {
        self.only_move || self.brilliant
    }
}

pub(crate) fn praise_candidate(a: &Assessment, features: &MoveFeatures) -> PraiseCandidate {
    if !a.played_is_best || features.is_natural() {
        return PraiseCandidate::default();
    }
    let only_move = a.second.is_some_and(|second| {
        a.best - second >= ONLY_MOVE_GAP
            && second <= ONLY_MOVE_MAX_SECOND
            && a.best >= ONLY_MOVE_MIN_BEST
    });
    let brilliant = features.is_sacrifice()
        && a.best >= BRILLIANT_MIN_WIN
        && a.second.is_none_or(|second| second < BRILLIANT_MAX_SECOND);
    PraiseCandidate {
        only_move,
        brilliant,
    }
}

/// Final positive judgement. `hard` tells whether a shallow search failed to
/// find the move (i.e. it is not the obvious engine choice).
///
/// * `!!` — a sound sacrifice that is either the only move or hard to find.
/// * `!`  — an only move that is hard to find, a sacrifice, or a quiet move
///   (an only move that is a capture or check found at shallow depth is just
///   a forcing tactic everybody sees).
pub(crate) fn praise_judgement(
    candidate: PraiseCandidate,
    features: &MoveFeatures,
    hard: bool,
) -> Option<MoveJudgement> {
    if candidate.brilliant && (candidate.only_move || hard) {
        return Some(MoveJudgement::Brilliant);
    }
    if candidate.only_move && (hard || features.is_sacrifice() || features.is_quiet()) {
        return Some(MoveJudgement::Good);
    }
    None
}

// ---------------------------------------------------------------------------
// Accuracy (lichess formulas)
// ---------------------------------------------------------------------------

/// Per-move accuracy from the mover's win percentage before and after.
pub(crate) fn move_accuracy(before: f64, after: f64) -> f64 {
    if after >= before {
        return 100.0;
    }
    let raw = 103.166_810_071_164_9 * (-0.043_544_153_867_539_51 * (before - after)).exp()
        - 3.166_924_740_191_411;
    // +1: lichess' "uncertainty bonus" for engine noise.
    (raw + 1.0).clamp(0.0, 100.0)
}

/// Game accuracy per side, lichess style: the mean of the volatility-weighted
/// mean and the harmonic mean of per-move accuracies. `white_wp` holds the
/// white win percentage of every position (initial included, so it is one
/// longer than the move list); `white_first` tells who moved first.
/// Returns `(white, black)`, `None` for a side without moves.
pub(crate) fn game_accuracy(white_wp: &[f64], white_first: bool) -> (Option<f64>, Option<f64>) {
    let moves = white_wp.len().saturating_sub(1);
    if moves == 0 {
        return (None, None);
    }
    let window = (moves / 10).clamp(2, 8).min(white_wp.len());
    let mut sums = [(0.0f64, 0.0f64, 0.0f64, 0usize); 2]; // (weighted, weights, inverse, count)
    for i in 0..moves {
        let white_moves = (i % 2 == 0) == white_first;
        let (before, after) = if white_moves {
            (white_wp[i], white_wp[i + 1])
        } else {
            (100.0 - white_wp[i], 100.0 - white_wp[i + 1])
        };
        let accuracy = move_accuracy(before, after);
        let start = (i + 2).saturating_sub(window).min(white_wp.len() - window);
        let weight = std_dev(&white_wp[start..start + window]).clamp(0.5, 12.0);
        let slot = &mut sums[usize::from(!white_moves)];
        slot.0 += accuracy * weight;
        slot.1 += weight;
        slot.2 += 1.0 / accuracy.max(1.0);
        slot.3 += 1;
    }
    let side = |(weighted, weights, inverse, count): (f64, f64, f64, usize)| {
        (count > 0).then(|| {
            let weighted_mean = weighted / weights;
            let harmonic = count as f64 / inverse;
            (weighted_mean + harmonic) / 2.0
        })
    };
    (side(sums[0]), side(sums[1]))
}

fn std_dev(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64;
    variance.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{CastlingMode, fen::Fen, uci::UciMove};

    fn pos(fen: &str) -> Chess {
        let fen: Fen = fen.parse().unwrap();
        fen.into_position(CastlingMode::Standard).unwrap()
    }

    fn mv(pos: &Chess, uci: &str) -> Move {
        uci.parse::<UciMove>().unwrap().to_move(pos).unwrap()
    }

    fn assessment(best: f64, played: f64, second: Option<f64>, played_is_best: bool) -> Assessment {
        Assessment {
            best,
            played,
            second,
            played_is_best,
            lost_mate: false,
        }
    }

    #[test]
    fn win_percent_matches_lichess_anchors() {
        assert!((Score::Cp(0).win_percent() - 50.0).abs() < 1e-9);
        assert!((Score::Cp(100).win_percent() - 59.1).abs() < 0.1);
        assert!((Score::Cp(-300).win_percent() - 24.9).abs() < 0.1);
        // Clamped at ±1000.
        assert_eq!(Score::Cp(5000).win_percent(), Score::Cp(1000).win_percent());
        assert_eq!(Score::Mate(3).win_percent(), 100.0);
        assert_eq!(Score::Mate(-1).win_percent(), 0.0);
        assert_eq!(Score::Mate(-2).negate(), Score::Mate(2));
    }

    #[test]
    fn error_thresholds() {
        let judge = |loss: f64| error_judgement(&assessment(60.0, 60.0 - loss, None, false));
        assert_eq!(judge(4.9), None);
        assert_eq!(judge(5.0), Some(MoveJudgement::Inaccuracy));
        assert_eq!(judge(10.0), Some(MoveJudgement::Mistake));
        assert_eq!(judge(15.0), Some(MoveJudgement::Blunder));
        // The engine's own choice is never an error, whatever the horizon noise.
        assert_eq!(error_judgement(&assessment(60.0, 30.0, None, true)), None);
        let lost_mate = Assessment {
            lost_mate: true,
            ..assessment(100.0, 99.0, None, false)
        };
        assert_eq!(error_judgement(&lost_mate), Some(MoveJudgement::Inaccuracy));
    }

    #[test]
    fn nags_are_standard() {
        assert_eq!(MoveJudgement::Good.nag(), 1);
        assert_eq!(MoveJudgement::Mistake.nag(), 2);
        assert_eq!(MoveJudgement::Brilliant.nag(), 3);
        assert_eq!(MoveJudgement::Blunder.nag(), 4);
        assert_eq!(MoveJudgement::Inaccuracy.nag(), 6);
    }

    #[test]
    fn recapture_is_natural() {
        // 1.e4 d5 2.exd5 Qxd5: the queen recaptures on d5.
        let before = pos("rnbqkbnr/ppp1pppp/8/3P4/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2");
        let prev_pos = pos("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2");
        let previous = mv(&prev_pos, "e4d5");
        let f = move_features(&before, &mv(&before, "d8d5"), Some(&previous));
        assert!(f.is_recapture);
        assert!(f.is_natural());
        assert!(!f.is_sacrifice());
    }

    #[test]
    fn grabbing_a_hanging_piece_is_natural() {
        // Black rook on d2 is undefended; Qxd2 wins it for free.
        let before = pos("4k3/8/8/8/8/8/3r4/3QK3 w - - 0 1");
        let f = move_features(&before, &mv(&before, "d1d2"), None);
        assert_eq!(f.simple_gain, 500);
        assert!(f.is_natural());
    }

    #[test]
    fn queen_offered_to_a_pawn_is_a_sacrifice() {
        // Qh7?? style offer: the queen steps next to a pawn that takes it.
        let before = pos("6k1/5p2/8/8/8/8/8/3QK3 w - - 0 1");
        let f = move_features(&before, &mv(&before, "d1g4"), None);
        assert!(!f.is_sacrifice(), "a safe square is no sacrifice: {f:?}");
        let f = move_features(&before, &mv(&before, "d1e2"), None);
        assert!(!f.is_sacrifice());
        let before = pos("6k1/5pp1/8/8/8/8/8/4K2Q w - - 0 1");
        let f = move_features(&before, &mv(&before, "h1h6"), None);
        assert!(f.is_sacrifice(), "Qh6 hangs the queen to gxh6: {f:?}");
        assert!(f.sacrifice >= 800);
        assert!(f.is_quiet());
    }

    #[test]
    fn already_hanging_material_is_not_a_new_sacrifice() {
        // The white rook on a5 already hangs to the black rook on a8; a
        // quiet king move does not offer anything new.
        let before = pos("r5k1/8/8/R7/8/8/8/6K1 w - - 0 1");
        let f = move_features(&before, &mv(&before, "g1h1"), None);
        assert!(!f.is_sacrifice(), "{f:?}");
    }

    #[test]
    fn single_legal_move_is_natural() {
        // The queen checks from b2; taking it is the only legal move.
        let before = pos("k7/8/8/8/8/8/1q6/K7 w - - 0 1");
        assert_eq!(before.legal_moves().len(), 1);
        let only = before.legal_moves()[0];
        let f = move_features(&before, &only, None);
        assert!(f.is_natural());
    }

    #[test]
    fn praise_requires_the_best_move_and_a_real_gap() {
        let quiet = MoveFeatures {
            legal_moves: 30,
            ..MoveFeatures::default()
        };
        // Only move: best keeps equality, the alternative loses.
        let c = praise_candidate(&assessment(50.0, 50.0, Some(20.0), true), &quiet);
        assert!(c.only_move && !c.brilliant);
        assert_eq!(praise_judgement(c, &quiet, false), Some(MoveJudgement::Good));
        // Not the best move: nothing.
        assert!(!praise_candidate(&assessment(50.0, 49.0, Some(20.0), false), &quiet).any());
        // Alternatives keep winning anyway.
        assert!(!praise_candidate(&assessment(99.0, 99.0, Some(85.0), true), &quiet).any());
        // Best move still loses.
        assert!(!praise_candidate(&assessment(30.0, 30.0, Some(5.0), true), &quiet).any());

        // A forcing only move (capture) found at shallow depth is no `!`.
        let forcing = MoveFeatures {
            is_capture: true,
            ..quiet
        };
        let c = praise_candidate(&assessment(50.0, 50.0, Some(20.0), true), &forcing);
        assert_eq!(praise_judgement(c, &forcing, false), None);
        assert_eq!(praise_judgement(c, &forcing, true), Some(MoveJudgement::Good));
    }

    #[test]
    fn brilliant_needs_a_sound_sacrifice() {
        let sac = MoveFeatures {
            legal_moves: 30,
            sacrifice: 320,
            ..MoveFeatures::default()
        };
        let c = praise_candidate(&assessment(70.0, 70.0, Some(60.0), true), &sac);
        assert!(c.brilliant && !c.only_move);
        assert_eq!(praise_judgement(c, &sac, true), Some(MoveJudgement::Brilliant));
        // Found instantly and not forced: just a good engine move.
        assert_eq!(praise_judgement(c, &sac, false), None);
        // Unsound (mover worse afterwards).
        assert!(!praise_candidate(&assessment(40.0, 40.0, Some(30.0), true), &sac).brilliant);
        // Pointless flourish: the quiet alternatives were crushing too.
        assert!(!praise_candidate(&assessment(100.0, 100.0, Some(99.0), true), &sac).brilliant);
    }

    #[test]
    fn accuracy_formulas() {
        assert_eq!(move_accuracy(60.0, 70.0), 100.0);
        assert!((move_accuracy(50.0, 50.0) - 100.0).abs() < 1e-6);
        let blunder = move_accuracy(80.0, 20.0);
        assert!(blunder < 10.0, "{blunder}");
        // Perfect play both sides.
        let (w, b) = game_accuracy(&[50.0, 50.0, 50.0, 50.0], true);
        assert!((w.unwrap() - 100.0).abs() < 1e-6);
        assert!((b.unwrap() - 100.0).abs() < 1e-6);
        // White blunders once: white's accuracy drops, black's stays.
        let (w, b) = game_accuracy(&[50.0, 50.0, 50.0, 10.0, 10.0], true);
        assert!(w.unwrap() < 70.0, "{w:?}");
        assert!(b.unwrap() > 99.0, "{b:?}");
        assert_eq!(game_accuracy(&[50.0], true), (None, None));
        // Black to move first: one move, black's only.
        let (w, b) = game_accuracy(&[50.0, 50.0], false);
        assert!(w.is_none() && b.is_some());
    }
}
