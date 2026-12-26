use std::collections::HashMap;

use serde::Serialize;

use crate::Result;
use crate::annotation::{AnnotatedGame, AnnotatedMove};
use crate::board::BoardState;
use crate::types::{CbdbGameId, Color, GameDate, GameTags};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct GameTreeNode {
    pub fen: String,
    pub turn_color: Color,
    pub is_check: bool,
    pub is_checkmate: bool,
    pub legal_moves: HashMap<String, Vec<String>>,
    pub san: String,
    pub uci: String,
    pub nags: Vec<u8>,
    pub comment: Option<String>,
    pub tags: Vec<crate::annotation::CommentTag>,
    pub children: Vec<GameTreeNode>,
    /// The opening named at this node's position, if any (see
    /// [`crate::openings`]).
    pub opening: Option<crate::openings::OpeningName>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct GameViewData {
    pub game_id: u32,
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    pub initial_tags: Vec<crate::annotation::CommentTag>,
    pub tree: GameTreeNode,
    pub tags: GameTagsDto,
    pub clock_tag: String,
    pub has_eval_tags: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct GameTagsDto {
    pub white: String,
    pub black: String,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event: String,
    pub site: String,
    pub date: String,
    pub round: String,
    pub result: String,
    /// Non-standard PGN tags, in source-file order. Empty for games that
    /// carry none; the GUI may display them but must round-trip them
    /// unchanged on save.
    #[serde(default)]
    pub custom_tags: Vec<(String, String)>,
}

impl GameTagsDto {
    pub fn from_parts(tags: &GameTags, custom_tags: Vec<(String, String)>) -> Self {
        let mut dto = Self::from_tags_inner(tags);
        dto.custom_tags = custom_tags;
        dto
    }

    fn from_tags_inner(tags: &GameTags) -> Self {
        Self {
            white: tags.white.clone().unwrap_or_default(),
            black: tags.black.clone().unwrap_or_default(),
            white_elo: tags.white_elo,
            black_elo: tags.black_elo,
            event: tags.event.clone().unwrap_or_default(),
            site: tags.site.clone().unwrap_or_default(),
            date: tags
                .date
                .map(GameDate::to_pgn_string)
                .unwrap_or_else(|| "????.??.??".into()),
            round: tags.round.clone().unwrap_or_default(),
            result: tags
                .result
                .map(|r| r.as_pgn_str().to_string())
                .unwrap_or_else(|| "*".to_string()),
            custom_tags: Vec::new(),
        }
    }
}

pub fn load_game_view(db: &crate::Database, id: CbdbGameId) -> Result<GameViewData> {
    let game_info = db
        .get_game(id)?
        .ok_or_else(|| crate::ChessBrowserError::Other(format!("Game {} not found", id.0)))?;

    let annotations = db.get_game_annotations(id)?;
    let custom_tags = db.custom_tags(id)?;

    let mut view = build_game_view(
        id.0,
        game_info.initial_fen.clone(),
        &game_info.moves,
        annotations.as_ref(),
        &game_info.tags,
        None,
    )?;
    view.tags.custom_tags = custom_tags;
    Ok(view)
}

/// Renders a game view (tree, tags, initial comment) from a game's stored
/// mainline UCI list and optional annotations. Shared by the sqlite-backed
/// [`Database`](crate::Database) and the PGN-backed [`crate::PgnDatabase`].
pub fn build_game_view(
    game_id: u32,
    initial_fen: String,
    moves: &[String],
    annotations: Option<&AnnotatedGame>,
    tags: &GameTags,
    parsed_clock_tag: Option<&str>,
) -> Result<GameViewData> {
    let initial_comment = annotations.and_then(|a| a.initial_comment.clone());
    let initial_tags = annotations
        .map(|a| a.initial_tags.clone())
        .unwrap_or_default();

    let tree = if let Some(ann) = annotations {
        build_tree_from_annotations(&initial_fen, moves, &ann.moves)?
    } else {
        build_linear_tree(&initial_fen, moves)?
    };

    Ok(GameViewData {
        game_id,
        initial_fen,
        initial_comment,
        initial_tags,
        tree,
        tags: GameTagsDto::from_parts(tags, Vec::new()),
        clock_tag: parsed_clock_tag
            .map(str::to_owned)
            .unwrap_or_else(|| clock_tag_convention(annotations)),
        has_eval_tags: annotations_have_eval_tags(annotations),
    })
}

fn annotations_have_eval_tags(annotations: Option<&AnnotatedGame>) -> bool {
    let Some(annotations) = annotations else {
        return false;
    };

    annotations
        .initial_tags
        .iter()
        .any(|tag| tag.key == "%eval")
        || annotations.moves.iter().any(move_has_eval_tags)
}

fn move_has_eval_tags(mov: &AnnotatedMove) -> bool {
    mov.tags.iter().any(|tag| tag.key == "%eval")
        || mov.variations.iter().flatten().any(move_has_eval_tags)
}

fn clock_tag_convention(annotations: Option<&AnnotatedGame>) -> String {
    let mut clk = 0;
    let mut clkc = 0;
    if let Some(annotations) = annotations {
        for tag in &annotations.initial_tags {
            count_clock_tag(tag, &mut clk, &mut clkc);
        }
        for mov in &annotations.moves {
            count_clock_tags(mov, &mut clk, &mut clkc);
        }
    }
    if clk > clkc {
        "clk".to_string()
    } else {
        "clkc".to_string()
    }
}

fn count_clock_tags(mov: &AnnotatedMove, clk: &mut usize, clkc: &mut usize) {
    for tag in &mov.tags {
        count_clock_tag(tag, clk, clkc);
    }
    for variation in &mov.variations {
        for mov in variation {
            count_clock_tags(mov, clk, clkc);
        }
    }
}

fn count_clock_tag(tag: &crate::annotation::CommentTag, clk: &mut usize, clkc: &mut usize) {
    match tag.key.as_str() {
        "%clk" => *clk += 1,
        "%clkc" => *clkc += 1,
        _ => {}
    }
}

/// Replays the annotation moves from `board`, validating that every move
/// (mainline and variations) is legal and that variation nesting does not
/// exceed [`crate::MAX_VARIATION_DEPTH`]. Leaves `board` advanced past the
/// mainline move.
pub fn validate_annotated_move(
    board: &mut BoardState,
    mv: &AnnotatedMove,
    variation_depth: usize,
) -> Result<()> {
    for var_seq in &mv.variations {
        if variation_depth + 1 > crate::MAX_VARIATION_DEPTH {
            return Err(crate::ChessBrowserError::Other(format!(
                "Variation nesting exceeds the maximum depth of {}",
                crate::MAX_VARIATION_DEPTH
            )));
        }
        let mut var_board = board.clone();
        validate_annotated_sequence(&mut var_board, var_seq, variation_depth + 1)?;
    }
    if !mv.uci.is_empty() {
        board.apply_uci(&mv.uci).map_err(|e| {
            crate::ChessBrowserError::Other(format!(
                "Invalid move '{}' in annotations: {e}",
                mv.uci
            ))
        })?;
    }
    Ok(())
}

/// Replays a sequence of annotation moves, validating legality and variation
/// nesting. Leaves `board` advanced past the sequence.
pub fn validate_annotated_sequence(
    board: &mut BoardState,
    seq: &[AnnotatedMove],
    variation_depth: usize,
) -> Result<()> {
    for mv in seq {
        validate_annotated_move(board, mv, variation_depth)?;
    }
    Ok(())
}

fn build_tree_from_annotations(
    initial_fen: &str,
    mainline_ucis: &[String],
    annotations: &[AnnotatedMove],
) -> Result<GameTreeNode> {
    let mut board = BoardState::new(Some(initial_fen))?;

    let root = GameTreeNode {
        fen: board.fen(),
        turn_color: board.turn_color(),
        is_check: board.is_check(),
        is_checkmate: board.is_checkmate(),
        legal_moves: board.legal_moves_map(),
        opening: crate::openings::name_at(&board),
        san: String::new(),
        uci: String::new(),
        nags: Vec::new(),
        comment: None,
        tags: Vec::new(),
        children: build_mainline_children(&mut board, mainline_ucis, 0, annotations, 0)?,
    };

    Ok(root)
}

fn build_linear_tree(initial_fen: &str, ucis: &[String]) -> Result<GameTreeNode> {
    let mut board = BoardState::new(Some(initial_fen))?;

    let root = GameTreeNode {
        fen: board.fen(),
        turn_color: board.turn_color(),
        is_check: board.is_check(),
        is_checkmate: board.is_checkmate(),
        legal_moves: board.legal_moves_map(),
        opening: crate::openings::name_at(&board),
        san: String::new(),
        uci: String::new(),
        nags: Vec::new(),
        comment: None,
        tags: Vec::new(),
        children: build_linear_children(&mut board, ucis, 0)?,
    };

    Ok(root)
}

fn build_mainline_children(
    board: &mut BoardState,
    ucis: &[String],
    uci_idx: usize,
    annotations: &[AnnotatedMove],
    ann_idx: usize,
) -> Result<Vec<GameTreeNode>> {
    if uci_idx >= ucis.len() {
        return Ok(Vec::new());
    }

    let uci = &ucis[uci_idx];
    let ann = annotations.get(ann_idx);

    let san = match ann {
        Some(a) => a.san.clone(),
        None => board.san_for_uci(uci)?,
    };

    // Variations attached to a move are alternatives to it, played from the
    // position BEFORE the move (PGN semantics), so they become sibling nodes
    // of the move itself, not children of it. Children[1..] on a node are the
    // alternatives to children[0], played from the node's own fen.
    let pre_move_board = board.clone();

    board.apply_uci(uci)?;

    let mut node = GameTreeNode {
        fen: board.fen(),
        turn_color: board.turn_color(),
        is_check: board.is_check(),
        is_checkmate: board.is_checkmate(),
        legal_moves: board.legal_moves_map(),
        opening: crate::openings::name_at(board),
        san,
        uci: uci.clone(),
        nags: ann.map(|a| a.nags.clone()).unwrap_or_default(),
        comment: ann.and_then(|a| a.comment.clone()),
        tags: ann.map(|a| a.tags.clone()).unwrap_or_default(),
        children: Vec::new(),
    };

    node.children = build_mainline_children(board, ucis, uci_idx + 1, annotations, ann_idx + 1)?;

    let mut nodes = vec![node];
    if let Some(ann) = ann {
        for var_seq in &ann.variations {
            let mut var_board = pre_move_board.clone();
            nodes.extend(build_variation_chain(&mut var_board, var_seq)?);
        }
    }

    Ok(nodes)
}

fn build_linear_children(
    board: &mut BoardState,
    ucis: &[String],
    idx: usize,
) -> Result<Vec<GameTreeNode>> {
    if idx >= ucis.len() {
        return Ok(Vec::new());
    }

    let uci = &ucis[idx];
    let san = board.san_for_uci(uci)?;
    board.apply_uci(uci)?;

    let node = GameTreeNode {
        fen: board.fen(),
        turn_color: board.turn_color(),
        is_check: board.is_check(),
        is_checkmate: board.is_checkmate(),
        legal_moves: board.legal_moves_map(),
        opening: crate::openings::name_at(board),
        san,
        uci: uci.clone(),
        nags: Vec::new(),
        comment: None,
        tags: Vec::new(),
        children: build_linear_children(board, ucis, idx + 1)?,
    };

    Ok(vec![node])
}

/// Builds the sibling chain for a variation sequence. `children[0]` of the
/// returned head is the next move in the sequence; the first move's own
/// variations are returned as additional siblings alongside the head, since
/// a move's variations are alternatives to it played from the position
/// before it (same ply, e.g. root-level alternatives to the first move).
///
/// A variation chain ends with empty children, exactly like the mainline —
/// there is no blank "terminal" node. Moves with an empty UCI are skipped
/// (they cannot be applied to a board); this self-heals blank nodes that
/// earlier builds could leave in persisted data.
fn build_variation_chain(
    board: &mut BoardState,
    var_seq: &[AnnotatedMove],
) -> Result<Vec<GameTreeNode>> {
    let Some(first) = var_seq.first() else {
        return Ok(Vec::new());
    };

    if first.uci.is_empty() {
        return build_variation_chain(board, &var_seq[1..]);
    }

    let pre_move_board = board.clone();
    board.apply_uci(&first.uci)?;

    let node = GameTreeNode {
        fen: board.fen(),
        turn_color: board.turn_color(),
        is_check: board.is_check(),
        is_checkmate: board.is_checkmate(),
        legal_moves: board.legal_moves_map(),
        opening: crate::openings::name_at(board),
        san: first.san.clone(),
        uci: first.uci.clone(),
        nags: first.nags.clone(),
        comment: first.comment.clone(),
        tags: first.tags.clone(),
        children: build_variation_chain(board, &var_seq[1..])?,
    };

    let mut nodes = vec![node];
    for sub_var_seq in &first.variations {
        let mut sub_board = pre_move_board.clone();
        nodes.extend(build_variation_chain(&mut sub_board, sub_var_seq)?);
    }

    Ok(nodes)
}

/// Converts a rendered game tree back into an [`AnnotatedGame`], the inverse
/// of [`build_tree_from_annotations`].
///
/// The tree uses a uniform convention produced by the builders above:
/// `children[0]` is the mainline continuation (or the continuation of a
/// variation chain), and `children[1..]` are sibling variations. A node's
/// `children[1..]` replace its `children[0]` and are played from the node's
/// own fen, so they become the variations of the following move in the
/// PGN-style output (an [`AnnotatedMove`]'s variations are alternatives to
/// it, played from the position before it). The tree root carries no SAN/UCI;
/// its first child is the mainline and the initial comment is supplied
/// separately. Root-level sibling variations (added at the starting position)
/// attach to the first mainline move.
pub fn annotated_game_from_tree(
    initial_comment: Option<String>,
    tree: &GameTreeNode,
) -> AnnotatedGame {
    annotated_game_from_tree_with_initial_tags(initial_comment, Vec::new(), tree)
}

pub fn annotated_game_from_tree_with_initial_tags(
    initial_comment: Option<String>,
    initial_tags: Vec<crate::annotation::CommentTag>,
    tree: &GameTreeNode,
) -> AnnotatedGame {
    let moves = tree
        .children
        .first()
        .map(|main| chain_to_annotated(main, &tree.children[1..]))
        .unwrap_or_default();
    AnnotatedGame {
        initial_comment,
        initial_tags,
        moves,
    }
}

/// Walks a mainline chain starting at `node`, emitting one [`AnnotatedMove`]
/// per node. `extras` are sibling variation nodes that apply to `node` itself
/// (they replace it and are played from the position before it).
fn chain_to_annotated(node: &GameTreeNode, extras: &[GameTreeNode]) -> Vec<AnnotatedMove> {
    let mut moves = vec![AnnotatedMove {
        san: node.san.clone(),
        uci: node.uci.clone(),
        nags: node.nags.clone(),
        comment: node.comment.clone(),
        tags: node.tags.clone(),
        variations: extras.iter().map(|v| chain_to_annotated(v, &[])).collect(),
    }];

    if let Some(next) = node.children.first() {
        moves.extend(chain_to_annotated(next, &node.children[1..]));
    }

    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::CommentTag;

    fn annotated_move(tags: Vec<CommentTag>) -> AnnotatedMove {
        AnnotatedMove {
            san: "e4".into(),
            uci: "e2e4".into(),
            nags: Vec::new(),
            comment: None,
            tags,
            variations: Vec::new(),
        }
    }

    #[test]
    fn eval_tags_are_detected_in_initial_comments_and_moves() {
        let initial = AnnotatedGame {
            initial_comment: None,
            initial_tags: vec![CommentTag::new("%eval", "0.34,12")],
            moves: Vec::new(),
        };
        assert!(annotations_have_eval_tags(Some(&initial)));

        let mainline = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![annotated_move(vec![CommentTag::new("%eval", "0.34,12")])],
        };
        assert!(annotations_have_eval_tags(Some(&mainline)));
    }

    #[test]
    fn eval_tags_are_detected_in_variations() {
        let mut move_with_variation = annotated_move(Vec::new());
        move_with_variation.variations = vec![vec![annotated_move(vec![CommentTag::new(
            "%eval", "#3,18",
        )])]];
        let game = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![move_with_variation],
        };

        assert!(annotations_have_eval_tags(Some(&game)));
    }

    #[test]
    fn tree_nodes_carry_the_opening_of_their_position() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let name = |node: &GameTreeNode| node.opening.as_ref().map(|o| o.name.clone());
        let mv = |san: &str, uci: &str| AnnotatedMove {
            san: san.into(),
            uci: uci.into(),
            ..annotated_move(Vec::new())
        };

        let linear = build_linear_tree(start, &["e2e4".into(), "c7c5".into()]).unwrap();
        assert_eq!(name(&linear), None);
        assert_eq!(name(&linear.children[0]).as_deref(), Some("King's Pawn Game"));
        assert_eq!(name(&linear.children[0].children[0]).as_deref(), Some("Sicilian Defense"));

        // 1. e4 (1. d4) e5: the variation is a sibling of 1. e4 and is named too.
        let mut e4 = mv("e4", "e2e4");
        e4.variations = vec![vec![mv("d4", "d2d4")]];
        let tree =
            build_tree_from_annotations(start, &["e2e4".into(), "e7e5".into()], &[e4, mv("e5", "e7e5")])
                .unwrap();
        assert_eq!(name(&tree.children[1]).as_deref(), Some("Queen's Pawn Game"));
        let e5 = &tree.children[0].children[0];
        assert_eq!(e5.opening.as_ref().map(|o| o.eco.as_str()), Some("C20"));
    }

    #[test]
    fn absent_eval_tags_are_not_detected() {
        let game = AnnotatedGame {
            initial_comment: None,
            initial_tags: vec![CommentTag::new("%clk", "0:05:00")],
            moves: vec![annotated_move(vec![CommentTag::new("%emt", "0:01")])],
        };

        assert!(!annotations_have_eval_tags(None));
        assert!(!annotations_have_eval_tags(Some(&game)));
    }
}
