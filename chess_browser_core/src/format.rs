//! CBDB binary format definitions shared by every header-bearing file.
//!
//! Since format v4 each file starts with a 32-byte, self-describing header
//! that replaces the flat 8-byte header used through v3. Two version axes
//! exist:
//!
//! * [`LAYOUT_EPOCH`] — the cross-component contract. Bump only when
//!   components cannot evolve independently (header layout, manifest
//!   semantics, …).
//! * per-component [`component_version`] numbers — bump when exactly one
//!   component's payload layout changes, without forcing a rebuild or
//!   rewrite of anything else.
//!
//! Files carry their component identity ([`component`]) in the header, so a
//! directory is readable when *every* file's component version is understood
//! by the running build; no global version gate remains.
//!
//! [`CURRENT_VERSION`] is the user-facing era number (what `status` prints
//! and what migrations name in reports). It advances whenever any component
//! version or the epoch becomes newer than the previous release.

use crate::{ChessBrowserError, Result};
use std::io::Read;

pub const MAGIC: [u8; 4] = *b"CBDB";

/// Cross-component layout contract (epoch 1 = the v4 layout).
pub const LAYOUT_EPOCH: u16 = 1;

/// Highest layout epoch this build understands.
pub const MAX_SUPPORTED_EPOCH: u16 = LAYOUT_EPOCH;

/// User-facing format era. v4 introduced the self-describing header,
/// per-record checksums, optional zstd record compression and independent
/// component versioning; v5 compact game records that edits relocate
/// (`games.dat`/`games.idx` v2), the exact index v3 (single-game table,
/// stored next moves) and `games.facts`. `migrate` converts the games pair
/// of a v4 database; the derived files follow on their own.
pub const CURRENT_VERSION: u16 = 5;

/// Last format version written with the flat 8-byte header.
pub const LEGACY_MAX_VERSION: u16 = 3;

/// Size of the v4 header.
pub const HEADER_SIZE: usize = 32;
/// Size of the pre-v4 header.
pub const LEGACY_HEADER_SIZE: usize = 8;

/// Which part of the database a file belongs to. Stored in every header so
/// components can evolve (and be migrated) independently.
pub mod component {
    /// `games.dat` — variable-length game records.
    pub const STORAGE_DATA: u16 = 0;
    /// `games.idx` — fixed-size offset/hash entries.
    pub const STORAGE_INDEX: u16 = 1;
    /// Exact-position index segments (`positions/seg_*.{dat,idx}`).
    pub const EXACT_INDEX: u16 = 2;
    /// Piece-square mask index segments (`mask/seg_*.{dat,idx}`).
    pub const MASK_INDEX: u16 = 3;
    /// `games.facts` — per-game facts derived from `metadata.db`.
    pub const GAME_FACTS: u16 = 4;

    /// Human-readable name for reports and error messages.
    #[allow(dead_code)] // consumed by `verify` reporting
    pub fn name(id: u16) -> &'static str {
        match id {
            STORAGE_DATA => "games.dat",
            STORAGE_INDEX => "games.idx",
            EXACT_INDEX => "positions index",
            MASK_INDEX => "mask index",
            GAME_FACTS => "games.facts",
            _ => "unknown component",
        }
    }
}

/// Payload layout version of each component. Components evolve
/// independently: a change to one bumps only its own constant here (plus
/// `CURRENT_VERSION`) and ships a matching migration for that component.
pub mod component_version {
    use super::component;

    /// v2: records with 2-byte move codes, no stored standard start, a
    /// varint length and a CRC-32 seeded with the game id; records may sit
    /// anywhere and dead ones may remain (`games.idx` decides).
    /// (v1: CRC-64 framing with id and lengths, UCI text, optional zstd,
    /// records contiguous in id order.)
    pub const STORAGE_DATA: u16 = 2;
    /// v2: 32-byte header + 24-byte CRC'd entries, authoritative for record
    /// placement. (v1: same entries, offsets ascending in id order.)
    pub const STORAGE_INDEX: u16 = 2;
    /// v3: single-game positions in a packed `(key, game id)` table,
    /// shared positions as posting groups that carry each game's next
    /// move, both behind bucket directories; no key filter.
    /// (v2: front-coded index, id-only groups, bloom filter sidecar.)
    pub const EXACT_INDEX: u16 = 3;
    /// v2: one compressed game-id set per key (arrays, bitmaps or runs per
    /// 65,536-id chunk). (v1: delta-varint id lists.)
    pub const MASK_INDEX: u16 = 2;
    /// Generation and row count, then 8-byte rows.
    pub const GAME_FACTS: u16 = 1;

    /// Latest version for a component id. Unknown ids yield `None`.
    pub fn current(component_id: u16) -> Option<u16> {
        match component_id {
            component::STORAGE_DATA => Some(STORAGE_DATA),
            component::STORAGE_INDEX => Some(STORAGE_INDEX),
            component::EXACT_INDEX => Some(EXACT_INDEX),
            component::MASK_INDEX => Some(MASK_INDEX),
            component::GAME_FACTS => Some(GAME_FACTS),
            _ => None,
        }
    }
}

/// Header flag bits.
pub mod flags {
    /// `payload_checksum` is a valid xxh3-64 over all bytes after the
    /// header. Set only on files whose payload is immutable once sealed
    /// (index segments); append-heavy files (`games.dat`, `games.idx`)
    /// rely on per-record/per-entry checksums instead and clear this bit.
    pub const SEALED: u32 = 1 << 0;
}

/// Self-describing 32-byte file header (format v4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub epoch: u16,
    pub component_id: u16,
    pub component_version: u16,
    pub header_size: u16,
    pub flags: u32,
    pub payload_checksum: u64,
}

impl Header {
    /// Builds a header for `component_id` at that component's current
    /// version, unsealed and without a payload checksum.
    pub fn new(component_id: u16) -> Self {
        Self {
            epoch: LAYOUT_EPOCH,
            component_id,
            component_version: component_version::current(component_id).unwrap_or(0),
            header_size: HEADER_SIZE as u16,
            flags: 0,
            payload_checksum: 0,
        }
    }

    pub fn sealed(mut self, checksum: u64) -> Self {
        self.flags |= flags::SEALED;
        self.payload_checksum = checksum;
        self
    }

    #[allow(dead_code)] // consumed by `verify` integrity checks
    pub fn is_sealed(self) -> bool {
        self.flags & flags::SEALED != 0
    }

    pub fn encode(&self) -> [u8; HEADER_SIZE] {
        let mut buf = [0u8; HEADER_SIZE];
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4..6].copy_from_slice(&self.epoch.to_le_bytes());
        buf[6..8].copy_from_slice(&self.component_id.to_le_bytes());
        buf[8..10].copy_from_slice(&self.component_version.to_le_bytes());
        buf[10..12].copy_from_slice(&self.header_size.to_le_bytes());
        buf[12..16].copy_from_slice(&self.flags.to_le_bytes());
        buf[16..24].copy_from_slice(&self.payload_checksum.to_le_bytes());
        buf[24..32].copy_from_slice(&[0u8; 8]);
        buf
    }

    /// Decodes and validates a v4 header from raw bytes (magic included).
    ///
    /// Validation covers structural sanity only (magic, epoch support,
    /// header size, known component); version acceptance against the running
    /// build is the caller's policy because migration contexts intentionally
    /// read versions this build does not write.
    pub fn decode(buf: &[u8; HEADER_SIZE]) -> Result<Self> {
        if buf[0..4] != MAGIC {
            return Err(ChessBrowserError::InvalidFormat(
                "not a chess browser database file (bad magic)".into(),
            ));
        }
        let header = Self {
            epoch: u16::from_le_bytes(buf[4..6].try_into().unwrap()),
            component_id: u16::from_le_bytes(buf[6..8].try_into().unwrap()),
            component_version: u16::from_le_bytes(buf[8..10].try_into().unwrap()),
            header_size: u16::from_le_bytes(buf[10..12].try_into().unwrap()),
            flags: u32::from_le_bytes(buf[12..16].try_into().unwrap()),
            payload_checksum: u64::from_le_bytes(buf[16..24].try_into().unwrap()),
        };
        if header.epoch > MAX_SUPPORTED_EPOCH {
            return Err(ChessBrowserError::IncompatibleVersion {
                found: header.epoch,
                supported: MAX_SUPPORTED_EPOCH,
            });
        }
        if header.header_size != HEADER_SIZE as u16 {
            return Err(ChessBrowserError::InvalidFormat(format!(
                "unsupported header size {}",
                header.header_size
            )));
        }
        if component_version::current(header.component_id).is_none() {
            return Err(ChessBrowserError::InvalidFormat(format!(
                "unknown component id {}",
                header.component_id
            )));
        }
        Ok(header)
    }

    /// Errors unless this file's component is at the version this build
    /// writes. Used on normal open paths (not migration).
    pub fn ensure_current(&self) -> Result<()> {
        let expected = component_version::current(self.component_id);
        if expected != Some(self.component_version) {
            return Err(version_mismatch(self.component_id, self.component_version));
        }
        Ok(())
    }
}

/// Standard error for a component whose on-disk version differs from what
/// this build supports.
pub fn version_mismatch(component_id: u16, found: u16) -> ChessBrowserError {
    ChessBrowserError::IncompatibleVersion {
        found,
        supported: component_version::current(component_id).unwrap_or(0),
    }
}

/// What [`peek_header`] found at the start of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawHeader {
    /// Pre-v4 flat header carrying one global version number.
    Legacy { version: u16 },
    /// v4 self-describing header.
    Current(Header),
}

/// Reads the leading bytes of a stream and classifies the header generation.
///
/// Disambiguation between generations relies on the v4 header being exactly
/// [`HEADER_SIZE`] bytes with `header_size` echoed at offset 10 and the
/// epoch at offset 4. Legacy files carry their global version at offset 4;
/// every legacy version seen in the wild (1–3) differs from
/// [`LAYOUT_EPOCH`], so a well-formed v4 header cannot collide with them.
///
/// Any other value at offset 4 (above [`LEGACY_MAX_VERSION`]) can only come
/// from a newer build's layout epoch, so it is reported as
/// `IncompatibleVersion` instead of being mistaken for a legacy file — callers
/// treat legacy files as droppable, and must never drop a newer one. For the
/// same reason the next layout epoch must skip 2 and 3: those values are
/// indistinguishable from the legacy v2/v3 flat headers.
///
/// Returns `InvalidFormat` when the stream is too short or carries a foreign
/// magic value.
pub fn peek_header<R: Read>(reader: &mut R) -> Result<RawHeader> {
    let mut buf = [0u8; HEADER_SIZE];
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }

    if filled < LEGACY_HEADER_SIZE {
        return Err(ChessBrowserError::InvalidFormat(
            "file is too short to contain a database header".into(),
        ));
    }
    if buf[0..4] != MAGIC {
        return Err(ChessBrowserError::InvalidFormat(
            "not a chess browser database file".into(),
        ));
    }

    let legacy_version = u16::from_le_bytes(buf[4..6].try_into().unwrap());
    let looks_v4 = filled >= HEADER_SIZE
        && legacy_version == LAYOUT_EPOCH
        && u16::from_le_bytes(buf[10..12].try_into().unwrap()) == HEADER_SIZE as u16;

    if looks_v4 {
        Ok(RawHeader::Current(Header::decode(&buf)?))
    } else if legacy_version > LEGACY_MAX_VERSION {
        Err(ChessBrowserError::IncompatibleVersion {
            found: legacy_version,
            supported: MAX_SUPPORTED_EPOCH,
        })
    } else {
        Ok(RawHeader::Legacy {
            version: legacy_version,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn header_roundtrips_all_components() {
        for id in [
            component::STORAGE_DATA,
            component::STORAGE_INDEX,
            component::EXACT_INDEX,
            component::MASK_INDEX,
            component::GAME_FACTS,
        ] {
            let header = Header::new(id);
            assert_eq!(
                header.component_version,
                component_version::current(id).unwrap()
            );
            let decoded = Header::decode(&header.encode()).unwrap();
            assert_eq!(decoded, header);
            assert!(!decoded.is_sealed());

            let sealed = header.sealed(0xDEAD_BEEF_1234_5678);
            let decoded = Header::decode(&sealed.encode()).unwrap();
            assert!(decoded.is_sealed());
            assert_eq!(decoded.payload_checksum, 0xDEAD_BEEF_1234_5678);
        }
    }

    #[test]
    fn decode_rejects_bad_magic() {
        let mut buf = Header::new(component::STORAGE_DATA).encode();
        buf[0] = b'X';
        assert!(Header::decode(&buf).is_err());
    }

    #[test]
    fn decode_rejects_future_epoch() {
        let mut header = Header::new(component::STORAGE_DATA);
        header.epoch = MAX_SUPPORTED_EPOCH + 1;
        assert!(matches!(
            Header::decode(&header.encode()),
            Err(ChessBrowserError::IncompatibleVersion { .. })
        ));
    }

    #[test]
    fn decode_rejects_unknown_component() {
        let mut header = Header::new(component::STORAGE_DATA);
        header.component_id = 99;
        assert!(Header::decode(&header.encode()).is_err());
    }

    #[test]
    fn decode_rejects_wrong_header_size() {
        let mut header = Header::new(component::STORAGE_DATA);
        header.header_size = 16;
        assert!(Header::decode(&header.encode()).is_err());
    }

    #[test]
    fn ensure_current_accepts_current_and_rejects_other_versions() {
        let header = Header::new(component::STORAGE_DATA);
        header.ensure_current().unwrap();

        let mut stale = header;
        stale.component_version += 1;
        assert!(stale.ensure_current().is_err());
    }

    #[test]
    fn peek_classifies_legacy_and_current_headers() {
        let mut legacy = Vec::new();
        legacy.extend_from_slice(&MAGIC);
        legacy.extend_from_slice(&3u16.to_le_bytes());
        legacy.extend_from_slice(&0u16.to_le_bytes());
        legacy.extend_from_slice(&[0u8; 40]);
        assert_eq!(
            peek_header(&mut Cursor::new(legacy)).unwrap(),
            RawHeader::Legacy { version: 3 }
        );

        let mut current = Header::new(component::MASK_INDEX)
            .sealed(42)
            .encode()
            .to_vec();
        current.extend_from_slice(&[1, 2, 3]);
        assert_eq!(
            peek_header(&mut Cursor::new(current)).unwrap(),
            RawHeader::Current(Header::new(component::MASK_INDEX).sealed(42))
        );
    }

    #[test]
    fn peek_reports_unknown_header_word_as_newer_not_legacy() {
        // A word at offset 4 above the legacy range can only be a layout
        // epoch this build does not know; callers drop legacy files, so it
        // must never be classified as one.
        for word in [LEGACY_MAX_VERSION + 1, 7, u16::MAX] {
            let mut buf = Vec::new();
            buf.extend_from_slice(&MAGIC);
            buf.extend_from_slice(&word.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&[0u8; 40]);
            match peek_header(&mut Cursor::new(buf)) {
                Err(ChessBrowserError::IncompatibleVersion { found, supported }) => {
                    assert_eq!(found, word);
                    assert!(found > supported);
                }
                other => panic!("word {word}: expected IncompatibleVersion, got {other:?}"),
            }
        }
    }

    #[test]
    fn peek_rejects_short_stream_and_foreign_magic() {
        let err = peek_header(&mut Cursor::new(vec![b'C'; 4])).unwrap_err();
        assert!(matches!(err, ChessBrowserError::InvalidFormat(_)));

        let mut foreign = vec![b'X'; 40];
        foreign[0..4].copy_from_slice(b"PGN!");
        let err = peek_header(&mut Cursor::new(foreign)).unwrap_err();
        assert!(matches!(err, ChessBrowserError::InvalidFormat(_)));
    }

    #[test]
    fn legacy_versions_cannot_be_mistaken_for_v4_headers() {
        for version in 1..=LEGACY_MAX_VERSION {
            let mut buf = Vec::new();
            buf.extend_from_slice(&MAGIC);
            buf.extend_from_slice(&version.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&[0u8; 40]);
            assert_eq!(
                peek_header(&mut Cursor::new(buf)).unwrap(),
                RawHeader::Legacy { version },
                "legacy v{version} must classify as legacy"
            );
        }
    }
}
