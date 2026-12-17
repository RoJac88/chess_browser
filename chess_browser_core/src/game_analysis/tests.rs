use std::collections::{HashMap, HashSet};

use super::*;
use crate::annotation::annotated_from_ucis;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const DEPTH: u32 = 12;

fn ucis(moves: &[&str]) -> Vec<String> {
    moves.iter().map(|m| m.to_string()).collect()
}

fn fens(moves: &[String]) -> Vec<String> {
    Mainline::replay(START, moves).unwrap().fens
}

fn cp(score: i32, pv: &[&str]) -> UciLine {
    UciLine {
        pv: vec![],
        uci_pv: ucis(pv),
        score_cp: Some(score),
        score_mate: None,
    }
}

fn mate(n: i32, pv: &[&str]) -> UciLine {
    UciLine {
        pv: vec![],
        uci_pv: ucis(pv),
        score_cp: None,
        score_mate: Some(n),
    }
}

/// Scripted engine: full-depth results keyed by FEN, shallow probes keyed
/// by FEN (first move only). Unscripted positions get a quiet "equal,
/// the game move is best" answer so only the scripted plies matter.
#[derive(Default)]
struct FakeEngine {
    results: HashMap<String, Vec<UciLine>>,
    probes: HashMap<String, String>,
    next_moves: HashMap<String, String>,
    searches: Vec<(String, u32)>,
    cancel_after: Option<usize>,
}

impl FakeEngine {
    fn for_game(moves: &[String]) -> Self {
        let fens = fens(moves);
        let next_moves = fens
            .iter()
            .zip(moves)
            .map(|(fen, uci)| (fen.clone(), uci.clone()))
            .collect();
        Self {
            next_moves,
            ..Self::default()
        }
    }
}

impl PositionSearcher for FakeEngine {
    async fn search(&mut self, fen: &str, depth: u32) -> Result<SearchResult, SearchError> {
        if self.cancel_after.is_some_and(|n| self.searches.len() >= n) {
            return Err(SearchError::Cancelled);
        }
        self.searches.push((fen.to_string(), depth));
        if depth < DEPTH {
            let first = self
                .probes
                .get(fen)
                .or_else(|| self.next_moves.get(fen))
                .cloned()
                .unwrap_or_default();
            return Ok(SearchResult {
                depth,
                lines: vec![cp(0, &[first.as_str()])],
            });
        }
        let lines = self.results.get(fen).cloned().unwrap_or_else(|| {
            let next = self.next_moves.get(fen).cloned().unwrap_or_else(|| "a2a3".into());
            vec![cp(0, &[next.as_str()])]
        });
        Ok(SearchResult { depth, lines })
    }
}

fn run(engine: &mut FakeEngine, moves: &[String], opening: Option<OpeningReport>) -> GameAnalysis {
    let options = AnalysisOptions {
        depth: DEPTH,
        natural_depth: 4,
        variation_plies: 6,
    };
    let fut = analyze_game(engine, START, moves, options, "Fake", opening, |_, _| {});
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(fut)
        .unwrap()
}

/// 1.e4 e5 2.Qh5 Nc6 3.Bc4 Nf6?? 4.Qxf7#
fn scholars_mate() -> Vec<String> {
    ucis(&["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"])
}

#[test]
fn blunder_into_mate_is_flagged_with_the_refutation_line() {
    let moves = scholars_mate();
    let fens = fens(&moves);
    let mut engine = FakeEngine::for_game(&moves);
    // Before 3...Nf6: Qe7 holds (white +0.30); Nf6 is not among the lines.
    engine.results.insert(
        fens[5].clone(),
        vec![cp(30, &["d8e7", "g1f3"]), cp(60, &["g7g6", "h5f3"])],
    );
    // After 3...Nf6: white mates in one.
    engine.results.insert(fens[6].clone(), vec![mate(1, &["h5f7"])]);

    let analysis = run(&mut engine, &moves, None);
    assert_eq!(analysis.plies.len(), 7);
    let nf6 = &analysis.plies[5];
    assert_eq!(nf6.judgement, Some(MoveJudgement::Blunder));
    assert_eq!(nf6.eval, Some(EvalScore { cp: None, mate: Some(1) }));
    assert_eq!(nf6.best_line, ucis(&["d8e7", "g1f3"]));
    let comment = nf6.comment.as_deref().unwrap();
    assert!(comment.contains("Checkmate is now unavoidable"), "{comment}");
    assert!(comment.contains("Qe7 was best"), "{comment}");
    assert!(comment.starts_with("(+0.30 → #1)"), "{comment}");
    // The mating move: game over, no eval, the engine's choice → no error.
    let qxf7 = &analysis.plies[6];
    assert_eq!(qxf7.eval, None);
    assert_eq!(qxf7.judgement, None);
    assert_eq!(analysis.black.blunders, 1);
    assert_eq!(analysis.white.blunders, 0);
    assert!(analysis.black.accuracy.unwrap() < analysis.white.accuracy.unwrap());
    // The final (mated) position is never searched.
    assert!(engine.searches.iter().all(|(fen, _)| fen != &fens[7]));
    assert!(analysis.summary_line().contains("Black"), "{}", analysis.summary_line());
}

#[test]
fn small_losses_grade_as_inaccuracy_then_mistake() {
    let moves = ucis(&["e2e4", "e7e5", "g1f3", "f7f6"]);
    let fens = fens(&moves);
    let mut engine = FakeEngine::for_game(&moves);
    // 2...f6: best keeps 0.00, f6 (in multipv) drops to +0.60 → ~8.6% loss.
    engine.results.insert(
        fens[3].clone(),
        vec![cp(0, &["b8c6"]), cp(60, &["f7f6", "f3e5"])],
    );
    let analysis = run(&mut engine, &moves, None);
    assert_eq!(analysis.plies[3].judgement, Some(MoveJudgement::Inaccuracy));

    engine.results.insert(
        fens[3].clone(),
        vec![cp(0, &["b8c6"]), cp(150, &["f7f6", "f3e5"])],
    );
    let analysis = run(&mut engine, &moves, None);
    assert_eq!(analysis.plies[3].judgement, Some(MoveJudgement::Mistake));
}

#[test]
fn quiet_hard_only_move_is_good() {
    let moves = ucis(&["e2e4", "e7e5", "g1f3", "d7d6"]);
    let fens = fens(&moves);
    let mut engine = FakeEngine::for_game(&moves);
    // 2...d6 is the engine's choice and the alternative loses badly.
    engine.results.insert(
        fens[3].clone(),
        vec![cp(10, &["d7d6"]), cp(250, &["f7f6"])],
    );
    // A shallow probe prefers another move: hard to find.
    engine.probes.insert(fens[3].clone(), "b8c6".into());
    let analysis = run(&mut engine, &moves, None);
    assert_eq!(analysis.plies[3].judgement, Some(MoveJudgement::Good));
    assert_eq!(analysis.plies[3].comment.as_deref(), Some("Only move."));
    assert_eq!(analysis.black.good, 1);
    // Probes ran at the natural depth only for that candidate.
    let probes: Vec<_> = engine.searches.iter().filter(|(_, d)| *d < DEPTH).collect();
    assert_eq!(probes.len(), 1);
}

#[test]
fn book_moves_are_never_judged_and_opening_notes_are_attached() {
    let moves = ucis(&["e2e4", "e7e5", "g1f3", "f7f6"]);
    let fens = fens(&moves);
    let mut engine = FakeEngine::for_game(&moves);
    // Scripted "error" on a book move must be ignored.
    engine.results.insert(
        fens[1].clone(),
        vec![cp(0, &["c7c5"]), cp(200, &["e7e5"])],
    );
    let opening = OpeningReport {
        last_book_ply: Some(2),
        book_games: Some(42),
        novelty_ply: Some(3),
        known_moves: vec![KnownMove {
            uci: "b8c6".into(),
            san: "Nc6".into(),
            games: 40,
        }],
        notable_games: vec![
            ReferenceGame {
                game_id: 7,
                white: "Morphy".into(),
                black: "Duke".into(),
                white_elo: None,
                black_elo: None,
                event: Some("Paris".into()),
                year: Some(1858),
                result: "1-0".into(),
                continuation: ucis(&["b8c6", "f1b5", "a7a6"]),
            },
            ReferenceGame {
                game_id: 9,
                white: "Anderssen".into(),
                black: "Kieseritzky".into(),
                white_elo: None,
                black_elo: None,
                event: None,
                year: Some(1851),
                result: "1-0".into(),
                continuation: ucis(&["d7d6"]),
            },
        ],
        ..OpeningReport::default()
    };
    let mut opening = opening;
    opening.closest_game = Some(ClosestGame {
        game: opening.notable_games[0].clone(),
        shared_positions: 0,
    });
    let analysis = run(&mut engine, &moves, Some(opening));
    assert_eq!(analysis.plies[1].judgement, None);
    let book = analysis.plies[2].comment.as_deref().unwrap();
    assert_eq!(
        book,
        "Last book move (42 reference games). Other notable games: Anderssen – Kieseritzky, 1851, 1-0."
    );
    let novelty = &analysis.plies[3];
    assert!(novelty.novelty);
    assert_eq!(
        novelty.comment.as_deref(),
        Some("Novelty. Previously played: Nc6 (40).")
    );
    // The closest game is featured at the novelty...
    assert_eq!(novelty.references.len(), 1);
    assert_eq!(novelty.references[0].line, ucis(&["b8c6", "f1b5", "a7a6"]));
    assert_eq!(
        novelty.references[0].credit,
        "Closest game: Morphy – Duke, Paris 1858, 1-0"
    );
    assert!(analysis.plies.iter().take(3).all(|p| p.references.is_empty()));

    // ...and merged in full as a variation credited on its last move.
    let game = annotated_from_ucis(START, &moves).unwrap();
    let merged = apply_game_analysis(&game, START, &analysis).unwrap();
    let featured = merged.moves[3]
        .variations
        .iter()
        .find(|v| v[0].uci == "b8c6")
        .expect("reference variation");
    let sans: Vec<&str> = featured.iter().map(|m| m.san.as_str()).collect();
    assert_eq!(sans, vec!["Nc6", "Bb5", "a6"]);
    assert_eq!(
        featured[2].comment.as_deref(),
        Some("Closest game: Morphy – Duke, Paris 1858, 1-0")
    );
    assert!(featured[..2].iter().all(|m| m.comment.is_none()));
    let twice = apply_game_analysis(&merged, START, &analysis).unwrap();
    assert_eq!(twice, merged);
}

#[test]
fn cancellation_surfaces_as_cancelled() {
    let moves = scholars_mate();
    let mut engine = FakeEngine::for_game(&moves);
    engine.cancel_after = Some(3);
    let fut = analyze_game(
        &mut engine,
        START,
        &moves,
        AnalysisOptions::with_depth(DEPTH),
        "Fake",
        None,
        |_, _| {},
    );
    let result = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(fut);
    assert_eq!(result.unwrap_err(), AnalysisError::Cancelled);
}

/// `(id, white_elo, black_elo, moves from START)`.
type FakeGame = (u32, Option<u16>, Option<u16>, Vec<String>);

/// Reference games, indexed
/// like the real database: by position regardless of move counters, each
/// game once, `exclude` left out of everything but the move statistics.
struct FakeReference {
    games: Vec<FakeGame>,
    exclude: Option<u32>,
}

impl FakeReference {
    fn new(games: &[(u32, u16, u16, &[&str])]) -> Self {
        Self {
            games: games
                .iter()
                .map(|(id, w, b, moves)| (*id, Some(*w), Some(*b), ucis(moves)))
                .collect(),
            exclude: None,
        }
    }

    /// Index of the game's first position equal to `fen`.
    fn first_match(moves: &[String], fen: &str) -> Option<usize> {
        fens(moves).iter().position(|f| fen_key(f) == fen_key(fen))
    }
}

impl OpeningReference for FakeReference {
    fn position_ids(&mut self, fen: &str) -> crate::Result<Vec<u32>> {
        Ok(self
            .games
            .iter()
            .filter(|(id, .., moves)| Some(*id) != self.exclude && Self::first_match(moves, fen).is_some())
            .map(|(id, ..)| *id)
            .collect())
    }
    fn known_moves(&mut self, fen: &str, limit: usize) -> crate::Result<Vec<KnownMove>> {
        let mut counts: HashMap<String, u64> = HashMap::new();
        for (.., moves) in &self.games {
            if let Some(i) = Self::first_match(moves, fen)
                && let Some(uci) = moves.get(i)
            {
                *counts.entry(uci.clone()).or_default() += 1;
            }
        }
        let mut known: Vec<KnownMove> = counts
            .into_iter()
            .map(|(uci, games)| KnownMove {
                san: crate::uci::pv_to_san(fen, std::slice::from_ref(&uci))[0].clone(),
                uci,
                games,
            })
            .collect();
        known.sort_by(|a, b| b.games.cmp(&a.games).then(a.uci.cmp(&b.uci)));
        known.truncate(limit);
        Ok(known)
    }
    fn ratings(&mut self, ids: &[u32]) -> crate::Result<GameRatings> {
        Ok(self
            .games
            .iter()
            .filter(|(id, ..)| ids.contains(id))
            .map(|(id, w, b, _)| (*id, (*w, *b)))
            .collect())
    }
    fn rated_ids(&mut self, min_elo: u16) -> crate::Result<HashSet<u32>> {
        Ok(self
            .games
            .iter()
            .filter(|(id, w, b, _)| {
                Some(*id) != self.exclude && w.zip(*b).is_some_and(|(w, b)| w.min(b) >= min_elo)
            })
            .map(|(id, ..)| *id)
            .collect())
    }
    fn game_from(&mut self, id: u32, fen: &str) -> crate::Result<Option<ReferenceGame>> {
        let Some((_, w, b, moves)) = self.games.iter().find(|g| g.0 == id) else {
            return Ok(None);
        };
        Ok(Self::first_match(moves, fen).map(|i| ReferenceGame {
            game_id: id,
            white: format!("W{id}"),
            black: format!("B{id}"),
            white_elo: *w,
            black_elo: *b,
            event: None,
            year: None,
            result: "1-0".into(),
            continuation: moves[i..].to_vec(),
        }))
    }
}

#[test]
fn opening_report_finds_last_book_move_and_novelty() {
    let analysed: &[&str] = &["e2e4", "e7e5", "g1f3", "f7f6", "f3e5"];
    let moves = ucis(analysed);
    let mut reference = FakeReference::new(&[
        (1, 2200, 2200, &["e2e4", "e7e5", "g1f3", "b8c6"]),
        (2, 2100, 2100, &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]),
        (3, 2000, 2000, &["e2e4", "c7c5"]),
        // The analysed game itself, as stored in the reference.
        (9, 1500, 1500, analysed),
    ]);
    reference.exclude = Some(9);
    let report = opening_report(START, &moves, &mut reference).unwrap().unwrap();
    assert_eq!(report.last_book_ply, Some(2));
    assert_eq!(report.book_games, Some(2));
    assert_eq!(report.novelty_ply, Some(3));
    // The played move itself is filtered from the "previously played" list.
    assert_eq!(report.known_moves.len(), 1);
    assert_eq!(report.known_moves[0].san, "Nc6");
    assert_eq!(report.known_moves[0].games, 2);
    assert_eq!(report.transposition, None);

    // Unknown starting position → no report; fully known game → no report.
    let mut empty = FakeReference::new(&[]);
    assert!(opening_report(START, &moves, &mut empty).unwrap().is_none());
    let mut all = FakeReference::new(&[(1, 2000, 2000, analysed)]);
    assert!(opening_report(START, &moves, &mut all).unwrap().is_none());
}

/// Italian game with the novelty 4...h6, after which 5. c3 d6 transposes
/// back into a club game; the last grandmaster game left the line with
/// 3. Bb5 instead of 3. Bc4.
const ITALIAN: &[&str] = &[
    "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "d2d3", "h7h6", "c2c3", "d7d6",
];

fn italian_reference() -> FakeReference {
    FakeReference::new(&[
        (1, 2700, 2650, &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"]),
        // Stronger, but leaves for good at the novelty.
        (2, 2400, 2400, &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "d2d3", "f8e7"]),
        // Reaches the analysed position after 5...d6 by another move order.
        (
            3,
            2000,
            1900,
            &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "d2d3", "d7d6", "c2c3", "h7h6", "e1g1"],
        ),
        // Top-level, but rated on one side only.
        (4, 2800, 0, &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"]),
    ])
}

#[test]
fn opening_report_cites_the_closest_and_the_top_level_game() {
    let moves = ucis(ITALIAN);
    let report = opening_report(START, &moves, &mut italian_reference())
        .unwrap()
        .unwrap();
    assert_eq!(report.last_book_ply, Some(6));
    assert_eq!(report.novelty_ply, Some(7));
    assert_eq!(
        report.transposition,
        Some(Transposition { ply: 9, games: 1 })
    );
    let notable: Vec<u32> = report.notable_games.iter().map(|g| g.game_id).collect();
    assert_eq!(notable, vec![2, 3]);

    // Closeness beats strength.
    let closest = report.closest_game.as_ref().unwrap();
    assert_eq!(closest.game.game_id, 3);
    assert_eq!(closest.shared_positions, 1);
    assert_eq!(closest.game.continuation[0], "d7d6");

    // The latest game with both players at 2500+ left the line at 3. Bc4.
    let top = report.top_level_game.as_ref().unwrap();
    assert_eq!(top.ply, 4);
    assert_eq!(top.game.game_id, 1);
    assert_eq!(top.game.continuation, ucis(&["f1b5", "a7a6"]));

    let mut engine = FakeEngine::for_game(&moves);
    let analysis = run(&mut engine, &moves, Some(report));
    assert_eq!(
        analysis.plies[6].comment.as_deref(),
        Some("Last book move (2 reference games). Other notable games: W2 (2400) – B2 (2400), 1-0.")
    );
    assert_eq!(
        analysis.plies[7].comment.as_deref(),
        Some("Novelty. Previously played: d6 (1), Be7 (1).")
    );
    assert_eq!(
        analysis.plies[9].comment.as_deref(),
        Some("Transposes to a known position (1 reference game).")
    );
    let credits = |ply: usize| -> Vec<&str> {
        analysis.plies[ply].references.iter().map(|r| r.credit.as_str()).collect()
    };
    assert_eq!(
        credits(7),
        vec!["Closest game (1 later position in common): W3 (2000) – B3 (1900), 1-0"]
    );
    assert_eq!(credits(4), vec!["Top-level game: W1 (2700) – B1 (2650), 1-0"]);
    assert!(
        analysis
            .plies
            .iter()
            .enumerate()
            .all(|(i, p)| p.references.is_empty() || i == 4 || i == 7)
    );

    // Both merged as variations at their own moves.
    let game = annotated_from_ucis(START, &moves).unwrap();
    let merged = apply_game_analysis(&game, START, &analysis).unwrap();
    let top_line = &merged.moves[4].variations[0];
    assert_eq!(top_line[0].san, "Bb5");
    assert_eq!(
        top_line[1].comment.as_deref(),
        Some("Top-level game: W1 (2700) – B1 (2650), 1-0")
    );
    assert_eq!(merged.moves[7].variations[0][0].san, "d6");
    let twice = apply_game_analysis(&merged, START, &analysis).unwrap();
    assert_eq!(twice, merged);
}

#[test]
fn a_top_level_closest_game_is_cited_once() {
    let moves = ucis(ITALIAN);
    let mut reference = italian_reference();
    // Game 2 becomes a grandmaster game: strongest, top-level and (with no
    // game sharing later positions) also the closest.
    reference.games[1].1 = Some(2600);
    reference.games[1].2 = Some(2550);
    reference.games.remove(2);
    let report = opening_report(START, &moves, &mut reference).unwrap().unwrap();
    assert_eq!(report.transposition, None);
    let closest = report.closest_game.as_ref().unwrap();
    assert_eq!((closest.game.game_id, closest.shared_positions), (2, 0));
    let top = report.top_level_game.as_ref().unwrap();
    assert_eq!((top.game.game_id, top.ply), (2, 7));

    let mut engine = FakeEngine::for_game(&moves);
    let analysis = run(&mut engine, &moves, Some(report));
    let refs = &analysis.plies[7].references;
    assert_eq!(refs.len(), 1);
    assert_eq!(
        refs[0].credit,
        "Closest and top-level game: W2 (2600) – B2 (2550), 1-0"
    );
    assert_eq!(
        analysis.plies[6].comment.as_deref(),
        Some("Last book move (1 reference game).")
    );
}

#[test]
fn no_top_level_game_without_rated_grandmasters() {
    let moves = ucis(ITALIAN);
    let mut reference = italian_reference();
    reference.games.retain(|g| g.0 != 1);
    let report = opening_report(START, &moves, &mut reference).unwrap().unwrap();
    assert_eq!(report.top_level_game, None);
    assert_eq!(report.closest_game.unwrap().game.game_id, 3);
}

fn sample_analysis(moves: &[String]) -> GameAnalysis {
    let fens = fens(moves);
    let mut engine = FakeEngine::for_game(moves);
    engine.results.insert(
        fens[5].clone(),
        vec![cp(30, &["d8e7", "g1f3"]), cp(60, &["g7g6"])],
    );
    engine.results.insert(fens[6].clone(), vec![mate(1, &["h5f7"])]);
    run(&mut engine, moves, None)
}

#[test]
fn apply_merges_without_clobbering_user_annotations() {
    let moves = scholars_mate();
    let analysis = sample_analysis(&moves);
    let mut game = annotated_from_ucis(START, &moves).unwrap();
    // User work: a comment on Nf6 and a `!?` on Bc4.
    game.moves[5].comment = Some("Natural development?".into());
    game.moves[4].nags = vec![5];

    let merged = apply_game_analysis(&game, START, &analysis).unwrap();
    let nf6 = &merged.moves[5];
    assert_eq!(nf6.nags, vec![4]);
    assert!(nf6.comment.as_deref().unwrap().starts_with("Natural development? ("));
    assert_eq!(nf6.variations.len(), 1);
    assert_eq!(nf6.variations[0][0].san, "Qe7");
    assert_eq!(nf6.variations[0][1].san, "Nf3");
    assert!(nf6.tags.iter().any(|t| t.key == EVAL_TAG && t.value == "#1,12"));
    // User NAG kept; no judgement NAG added on top.
    assert_eq!(merged.moves[4].nags, vec![5]);
    // Equal-position evals on quiet moves.
    assert!(merged.moves[0].tags.iter().any(|t| t.key == EVAL_TAG && t.value == "0.00,12"));
    // The mating move carries no eval.
    assert!(!merged.moves[6].tags.iter().any(|t| t.key == EVAL_TAG));

    // Idempotent.
    let twice = apply_game_analysis(&merged, START, &analysis).unwrap();
    assert_eq!(twice, merged);
}

#[test]
fn apply_stops_at_a_diverging_mainline() {
    let moves = scholars_mate();
    let analysis = sample_analysis(&moves);
    let mut other = moves.clone();
    other[5] = "d8e7".into();
    other.truncate(6);
    let game = annotated_from_ucis(START, &other).unwrap();
    let merged = apply_game_analysis(&game, START, &analysis).unwrap();
    assert!(merged.moves[4].tags.iter().any(|t| t.key == EVAL_TAG));
    assert!(merged.moves[5].tags.is_empty());
    assert!(merged.moves[5].nags.is_empty());

    let elsewhere = "8/8/8/8/8/8/k7/K7 w - - 0 1";
    assert!(apply_game_analysis(&game, elsewhere, &analysis).is_err());
}

#[test]
fn eval_tag_formatting() {
    let e = EvalScore { cp: Some(-130), mate: None };
    assert_eq!(e.tag_value(18).as_deref(), Some("-1.30,18"));
    assert_eq!(e.display(), "-1.30");
    let m = EvalScore { cp: None, mate: Some(-3) };
    assert_eq!(m.tag_value(20).as_deref(), Some("#-3,20"));
    assert_eq!(EvalScore { cp: Some(25), mate: None }.display(), "+0.25");
}

/// End-to-end run against a real engine when one is installed (`stockfish`
/// on PATH, or `CHESS_BROWSER_TEST_ENGINE`); skipped otherwise.
#[test]
fn real_engine_smoke_and_prompt_cancellation() {
    let path = std::env::var("CHESS_BROWSER_TEST_ENGINE").unwrap_or_else(|_| "stockfish".into());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let Ok(mut engine) = crate::uci::UciEngine::launch(&path).await else {
            eprintln!("no UCI engine at {path}; skipping");
            return;
        };
        engine.set_option("MultiPV", "2").await.unwrap();
        engine.new_game().await.unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let moves = scholars_mate();
        let analysis = {
            let mut searcher = EngineSearcher {
                engine: &mut engine,
                cancel: &cancel,
            };
            analyze_game(
                &mut searcher,
                START,
                &moves,
                AnalysisOptions::with_depth(10),
                "Stockfish",
                None,
                |_, _| {},
            )
            .await
            .unwrap()
        };
        assert_eq!(analysis.plies[5].judgement, Some(MoveJudgement::Blunder));
        assert_eq!(analysis.plies[5].eval.and_then(|e| e.mate), Some(1));
        assert!(analysis.plies[5].comment.as_deref().unwrap().contains("unavoidable"));

        // A deep search is abandoned promptly once the flag is raised, and
        // the engine stays usable afterwards.
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let started = std::time::Instant::now();
        let result = engine.search(START, 60, &cancel).await;
        assert_eq!(result.unwrap_err(), SearchError::Cancelled);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        let never = std::sync::atomic::AtomicBool::new(false);
        let again = engine.search(START, 6, &never).await.unwrap();
        assert!(again.depth >= 6 && !again.lines.is_empty());
        engine.quit().await;
    });
}

