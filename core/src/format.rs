pub const MAGIC: [u8; 4] = *b"CBDB";
/// v3: the mask index stores deduplicated delta-varint game ids per
/// piece-square key (no ply); same-position matching is verified by replay.
pub const CURRENT_VERSION: u16 = 3;
pub const RESERVED: u16 = 0;
pub const HEADER_SIZE: usize = 8;
