//! Storage encodings of the two free-form `metadata.db` payloads.
//!
//! **Custom tags** (`metadata.custom_tags`, schema v7) are a BLOB holding
//! the tags in file order, one record each:
//!
//! ```text
//! head   varint   (name code << 1) | numeric flag
//! name   if name code = 0: varint length, UTF-8 bytes
//!        else BUILTIN_TAG_NAMES[name code − 1]
//! value  if numeric: varint (canonical decimal: no sign, no leading zero)
//!        else varint length, UTF-8 bytes
//! ```
//!
//! **Annotations** (`annotations.tree`, schema v7) are a zstd frame of the
//! annotation tree's JSON.
//!
//! Schema v6 stored both as JSON TEXT. Readers accept either form, telling
//! them apart by the SQLite value type, so rows written before a database
//! was compacted stay readable.

use rusqlite::types::ValueRef;

use crate::annotation::AnnotatedGame;
use crate::{ChessBrowserError, Result};

/// Tag names with a one-byte code. Part of the format: append only, never
/// reorder or remove. The code of `BUILTIN_TAG_NAMES[i]` is `i + 1`.
pub(crate) const BUILTIN_TAG_NAMES: [&str; 48] = [
    "ECO",
    "Opening",
    "Variation",
    "SubVariation",
    "WhiteFideId",
    "BlackFideId",
    "WhiteTitle",
    "BlackTitle",
    "WhiteTeam",
    "BlackTeam",
    "WhiteTeamCountry",
    "BlackTeamCountry",
    "EventDate",
    "EventType",
    "EventRounds",
    "EventCountry",
    "EventCategory",
    "Board",
    "Stage",
    "PlyCount",
    "Source",
    "SourceDate",
    "SourceTitle",
    "SourceVersion",
    "SourceVersionDate",
    "SourceQuality",
    "ImportDate",
    "Annotator",
    "Mode",
    "TimeControl",
    "Termination",
    "Time",
    "UTCDate",
    "UTCTime",
    "WhiteType",
    "BlackType",
    "WhiteUSCF",
    "BlackUSCF",
    "WhiteRatingDiff",
    "BlackRatingDiff",
    "WhiteClock",
    "BlackClock",
    "Variant",
    "Link",
    "GameId",
    "Section",
    "Remark",
    "EventSponsor",
];

// Every builtin name's head, `(code << 1) | 1`, fits in one varint byte.
const _: () = assert!(BUILTIN_TAG_NAMES.len() < 64);

/// zstd level for annotation trees: about 9× smaller than the JSON on
/// real databases, decoding in microseconds.
const ANNOTATION_ZSTD_LEVEL: i32 = 3;

fn builtin_code(name: &str) -> Option<u64> {
    BUILTIN_TAG_NAMES
        .iter()
        .position(|builtin| *builtin == name)
        .map(|index| index as u64 + 1)
}

/// The value as a `u64` when its decimal form round-trips exactly.
fn canonical_number(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    let canonical = !bytes.is_empty()
        && bytes.len() <= 19
        && bytes.iter().all(u8::is_ascii_digit)
        && (bytes[0] != b'0' || bytes.len() == 1);
    if canonical { value.parse().ok() } else { None }
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_str(out: &mut Vec<u8>, text: &str) {
    put_varint(out, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

/// Encodes a non-empty custom tag list (empty lists are stored as NULL).
pub(crate) fn encode_custom_tags(tags: &[(String, String)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(tags.len() * 12);
    for (name, value) in tags {
        let code = builtin_code(name).unwrap_or(0);
        let number = canonical_number(value);
        put_varint(&mut out, (code << 1) | u64::from(number.is_some()));
        if code == 0 {
            put_str(&mut out, name);
        }
        match number {
            Some(number) => put_varint(&mut out, number),
            None => put_str(&mut out, value),
        }
    }
    out
}

fn malformed(what: &str) -> ChessBrowserError {
    ChessBrowserError::DatabaseCorrupt(format!("malformed custom tags: {what}"))
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self
                .bytes
                .get(self.pos)
                .ok_or_else(|| malformed("truncated number"))?;
            self.pos += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(malformed("overlong number"))
    }

    fn string(&mut self) -> Result<String> {
        let len = usize::try_from(self.varint()?).map_err(|_| malformed("oversized text"))?;
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| malformed("truncated text"))?;
        let text = std::str::from_utf8(&self.bytes[self.pos..end])
            .map_err(|_| malformed("text is not UTF-8"))?;
        self.pos = end;
        Ok(text.to_string())
    }
}

/// Decodes a custom tag BLOB written by [`encode_custom_tags`].
pub(crate) fn decode_custom_tags(bytes: &[u8]) -> Result<Vec<(String, String)>> {
    let mut reader = Reader { bytes, pos: 0 };
    let mut tags = Vec::new();
    while reader.pos < bytes.len() {
        let head = reader.varint()?;
        let code = head >> 1;
        let name = if code == 0 {
            reader.string()?
        } else {
            let index = usize::try_from(code - 1).map_err(|_| malformed("unknown tag name"))?;
            BUILTIN_TAG_NAMES
                .get(index)
                .ok_or_else(|| malformed("unknown tag name"))?
                .to_string()
        };
        let value = if head & 1 == 1 {
            reader.varint()?.to_string()
        } else {
            reader.string()?
        };
        tags.push((name, value));
    }
    Ok(tags)
}

/// Reads a `custom_tags` value in either storage form.
pub(crate) fn custom_tags_from_sql(value: ValueRef<'_>) -> Result<Vec<(String, String)>> {
    match value {
        ValueRef::Null => Ok(Vec::new()),
        ValueRef::Blob(bytes) => decode_custom_tags(bytes),
        // Schema v6: a JSON array of [name, value] pairs.
        ValueRef::Text(json) => Ok(serde_json::from_slice(json)?),
        _ => Err(malformed("unexpected value type")),
    }
}

/// The v7 form of a stored `custom_tags` value, or `None` to keep it as it
/// is (NULL, already compact, or unreadable — never worse than before).
pub(crate) fn compact_custom_tags(value: ValueRef<'_>) -> Option<Vec<u8>> {
    let ValueRef::Text(json) = value else {
        return None;
    };
    let tags: Vec<(String, String)> = serde_json::from_slice(json).ok()?;
    if tags.is_empty() {
        return None;
    }
    Some(encode_custom_tags(&tags))
}

/// Compresses an annotation tree's JSON for storage.
pub(crate) fn encode_annotations(annotations: &AnnotatedGame) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(annotations)?;
    compress_annotation_json(&json)
}

/// Compresses already-serialized annotation JSON, keeping it byte for byte.
pub(crate) fn compress_annotation_json(json: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::bulk::compress(json, ANNOTATION_ZSTD_LEVEL)?)
}

/// Reads an `annotations.tree` value in either storage form.
pub(crate) fn annotations_from_sql(value: ValueRef<'_>) -> Result<AnnotatedGame> {
    match value {
        ValueRef::Blob(frame) => {
            let json = zstd::stream::decode_all(frame).map_err(|e| {
                ChessBrowserError::DatabaseCorrupt(format!("malformed annotations: {e}"))
            })?;
            Ok(serde_json::from_slice(&json)?)
        }
        // Schema v6: the JSON itself.
        ValueRef::Text(json) => Ok(serde_json::from_slice(json)?),
        _ => Err(ChessBrowserError::DatabaseCorrupt(
            "malformed annotations: unexpected value type".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{AnnotatedMove, CommentTag};

    fn tags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn custom_tags_roundtrip_exactly() {
        let cases = [
            tags(&[
                ("ECO", "B90"),
                ("WhiteFideId", "1503014"),
                ("PlyCount", "0"),
            ]),
            // Numbers that must stay text to round-trip.
            tags(&[
                ("WhiteFideId", "0123"),
                ("Board", ""),
                ("Board", "-4"),
                ("X", "1.5"),
            ]),
            tags(&[
                ("Board", "18446744073709551615"),
                ("Board", "99999999999999999999"),
            ]),
            // Unknown names, unicode, duplicates and file order are kept.
            tags(&[("Zeta", "ü"), ("ECO", "A00"), ("Zeta", "second"), ("", "")]),
        ];
        for case in cases {
            let encoded = encode_custom_tags(&case);
            assert_eq!(decode_custom_tags(&encoded).unwrap(), case);
            assert_eq!(
                custom_tags_from_sql(ValueRef::Blob(&encoded)).unwrap(),
                case
            );
        }
    }

    #[test]
    fn builtin_names_and_numbers_are_compact() {
        let encoded = encode_custom_tags(&tags(&[("WhiteFideId", "1503014"), ("ECO", "B90")]));
        // head + 3-byte varint, head + length + 3 bytes.
        assert_eq!(encoded.len(), 4 + 5);
        let mut unique = BUILTIN_TAG_NAMES.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), BUILTIN_TAG_NAMES.len());
        for name in crate::pgn_writer::STANDARD_TAGS {
            assert!(!BUILTIN_TAG_NAMES.contains(&name), "{name} is never custom");
        }
    }

    #[test]
    fn legacy_json_tags_are_read_and_compacted() {
        let json = r#"[["ECO","B90"],["Annotator","Me"]]"#;
        let expected = tags(&[("ECO", "B90"), ("Annotator", "Me")]);
        assert_eq!(
            custom_tags_from_sql(ValueRef::Text(json.as_bytes())).unwrap(),
            expected
        );
        let compact = compact_custom_tags(ValueRef::Text(json.as_bytes())).unwrap();
        assert_eq!(decode_custom_tags(&compact).unwrap(), expected);
        assert!(compact_custom_tags(ValueRef::Blob(&compact)).is_none());
        assert!(compact_custom_tags(ValueRef::Null).is_none());
        assert!(compact_custom_tags(ValueRef::Text(b"not json")).is_none());
        assert!(compact_custom_tags(ValueRef::Text(b"[]")).is_none());
        assert!(custom_tags_from_sql(ValueRef::Null).unwrap().is_empty());
    }

    #[test]
    fn malformed_tag_blobs_are_rejected() {
        let good = encode_custom_tags(&tags(&[("Zeta", "value")]));
        for cut in 1..good.len() {
            assert!(decode_custom_tags(&good[..cut]).is_err(), "cut at {cut}");
        }
        let unknown = [(BUILTIN_TAG_NAMES.len() as u8 + 1) << 1, 0];
        assert!(decode_custom_tags(&unknown).is_err());
        assert!(decode_custom_tags(&[0x00, 0x01, 0xff, 0x00]).is_err());
        assert!(decode_custom_tags(&[0xff; 11]).is_err());
    }

    #[test]
    fn annotations_roundtrip_in_both_forms() {
        let game = AnnotatedGame {
            initial_comment: Some("Intro".into()),
            initial_tags: vec![CommentTag::new("clk", "1:00:00")],
            moves: vec![AnnotatedMove {
                san: "e4".into(),
                uci: "e2e4".into(),
                nags: vec![1],
                comment: None,
                tags: Vec::new(),
                variations: vec![vec![AnnotatedMove {
                    san: "d4".into(),
                    uci: "d2d4".into(),
                    nags: Vec::new(),
                    comment: Some("also good".into()),
                    tags: Vec::new(),
                    variations: Vec::new(),
                }]],
            }],
        };
        let frame = encode_annotations(&game).unwrap();
        assert_eq!(annotations_from_sql(ValueRef::Blob(&frame)).unwrap(), game);
        let json = serde_json::to_string(&game).unwrap();
        assert_eq!(
            annotations_from_sql(ValueRef::Text(json.as_bytes())).unwrap(),
            game
        );
        let frame = compress_annotation_json(json.as_bytes()).unwrap();
        assert_eq!(annotations_from_sql(ValueRef::Blob(&frame)).unwrap(), game);
        assert!(annotations_from_sql(ValueRef::Blob(b"garbage")).is_err());
    }
}
