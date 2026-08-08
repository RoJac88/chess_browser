#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotatedGame {
    pub initial_comment: Option<String>,
    pub moves: Vec<AnnotatedMove>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotatedMove {
    pub san: String,
    pub uci: String,
    pub nags: Vec<u8>,
    pub comment: Option<String>,
    pub variations: Vec<Vec<AnnotatedMove>>,
}

impl AnnotatedGame {
    pub fn is_empty(&self) -> bool {
        self.initial_comment.is_none() && self.moves.iter().all(AnnotatedMove::is_empty)
    }
}

impl AnnotatedMove {
    /// A move carries no content when it has no NAGs, no comment, and no
    /// variations. Any variation is content, even if its moves are bare: the
    /// variation structure itself diverges from the mainline.
    fn is_empty(&self) -> bool {
        self.nags.is_empty() && self.comment.is_none() && self.variations.is_empty()
    }
}

pub fn nag_symbol(nag: u8) -> Option<&'static str> {
    match nag {
        1 => Some("!"),
        2 => Some("?"),
        3 => Some("!!"),
        4 => Some("??"),
        5 => Some("!?"),
        6 => Some("?!"),
        7 => Some("\u{25a1}"),
        10 => Some("="),
        13 => Some("\u{221e}"),
        14 => Some("\u{2a72}"),
        15 => Some("\u{2a71}"),
        16 => Some("\u{00b1}"),
        17 => Some("\u{2213}"),
        18 => Some("+\u{2212}"),
        19 => Some("\u{2212}+"),
        _ => None,
    }
}
