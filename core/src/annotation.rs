#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotatedGame {
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<CommentTag>,
    pub moves: Vec<AnnotatedMove>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotatedMove {
    pub san: String,
    pub uci: String,
    pub nags: Vec<u8>,
    pub comment: Option<String>,
    #[serde(default)]
    pub tags: Vec<CommentTag>,
    pub variations: Vec<Vec<AnnotatedMove>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommentTag {
    pub key: String,
    pub value: String,
}

impl CommentTag {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Maximum allowed depth of variation-within-variation nesting.
///
/// The mainline is deliberately unbounded: it is stored as a flat
/// `Vec<AnnotatedMove>` whose length has no effect on JSON nesting depth, so
/// games of any length (200+ moves) round-trip safely. Only *nested* variations
/// add nesting depth (roughly two JSON levels per level of nesting), and the
/// frontend-to-backend transport (Tauri IPC, `serde_json::Value`) is hard-capped
/// at [`TRANSPORT_DEPTH_LIMIT`], so variation nesting is bounded here to keep any
/// payload well below that. A variation chain's own length is still unbounded.
pub const MAX_VARIATION_DEPTH: usize = 4;

/// Hard nesting-depth cap of the Tauri IPC transport.
///
/// Tauri deserializes every command payload into a `serde_json::Value`, whose
/// decoder rejects input deeper than this many levels (see `serde_json`'s
/// `de.rs` and Tauri's `ipc/protocol.rs`). Payloads built from
/// [`AnnotatedGame`] stay far below it as long as variation nesting respects
/// [`MAX_VARIATION_DEPTH`], because mainline length adds no depth.
pub const TRANSPORT_DEPTH_LIMIT: usize = 128;

impl AnnotatedGame {
    pub fn is_empty(&self) -> bool {
        self.initial_comment.is_none()
            && self.initial_tags.is_empty()
            && self.moves.iter().all(AnnotatedMove::is_empty)
    }

    /// Deep copy with every NAG array normalized to canonical storage form.
    pub fn normalized(&self) -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: self.initial_comment.clone(),
            initial_tags: self.initial_tags.clone(),
            moves: self.moves.iter().map(AnnotatedMove::normalized).collect(),
        }
    }
}

impl AnnotatedMove {
    /// A move carries no content when it has no NAGs, no comment, and no
    /// variations. Any variation is content, even if its moves are bare: the
    /// variation structure itself diverges from the mainline.
    fn is_empty(&self) -> bool {
        self.nags.is_empty()
            && self.comment.is_none()
            && self.tags.is_empty()
            && self.variations.is_empty()
    }

    /// Deep copy with the NAG array normalized to canonical storage form.
    pub fn normalized(&self) -> AnnotatedMove {
        AnnotatedMove {
            san: self.san.clone(),
            uci: self.uci.clone(),
            nags: normalize_nags(self.nags.clone()),
            comment: self.comment.clone(),
            tags: self.tags.clone(),
            variations: self
                .variations
                .iter()
                .map(|v| v.iter().map(AnnotatedMove::normalized).collect())
                .collect(),
        }
    }
}

/// Normalizes a NAG array to the canonical storage form: duplicate NAGs
/// removed and remaining values sorted ascending.
///
/// This is purely a storage normalization — it never drops distinct NAGs or
/// merges/validates them. Import, save, and edit paths all funnel through it so
/// that stored data, whatever its origin (arbitrary combinations included), is
/// always in a single canonical order.
pub fn normalize_nags(mut nags: Vec<u8>) -> Vec<u8> {
    nags.sort_unstable();
    nags.dedup();
    nags
}

/// Builds a plain annotation tree (SAN + UCI, no NAGs, comments or
/// variations) for a mainline of UCIs, replayed from `initial_fen`.
///
/// Moves that cannot be replayed from the position (e.g. because an earlier
/// move was illegal) are skipped, mirroring how stored move lists are turned
/// into editable annotations elsewhere.
pub fn annotated_from_ucis(initial_fen: &str, ucis: &[String]) -> crate::Result<AnnotatedGame> {
    let mut board = crate::board::BoardState::new(Some(initial_fen))?;
    let moves = ucis
        .iter()
        .filter_map(|uci| {
            let san = board.san_for_uci(uci).ok()?;
            board.apply_uci(uci).ok()?;
            Some(AnnotatedMove {
                san,
                uci: uci.clone(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            })
        })
        .collect();
    Ok(AnnotatedGame {
        initial_comment: None,
        initial_tags: Vec::new(),
        moves,
    })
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
