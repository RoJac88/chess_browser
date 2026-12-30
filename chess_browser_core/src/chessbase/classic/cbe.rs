//! Teams: the CBE team index and the CBJ file that says who played for whom.
//!
//! CBE belongs to the layout family of CBP and CBT: a 28-byte header (count
//! at 0, record size without the 9-byte tree node at 12, grown by the byte
//! at 24), then records with the name at offset 9. CBJ has one record per
//! CBH record, holding what the older format had no room for; it starts
//! with the ids of the two teams.
//!
//! Nothing but the crosstable needs teams, so damaged files cost only them.

use std::path::Path;

use crate::Result;

const CBE_HEADER_SIZE: usize = 28;
const TREE_NODE_SIZE: usize = 9;
const NAME: std::ops::Range<usize> = 9..54;
const NUMBER: std::ops::Range<usize> = 54..58;

const CBJ_HEADER_SIZE: usize = 32;

pub struct TeamIndex {
    /// Display names by team id.
    names: Vec<Option<String>>,
    /// The CBJ file and its record size.
    games: Option<(memmap2::Mmap, usize)>,
}

fn le_u32(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + 4)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

fn read_names(data: &[u8]) -> Option<Vec<Option<String>>> {
    let size = le_u32(data, 12)?.checked_add(TREE_NODE_SIZE)?;
    let start = CBE_HEADER_SIZE + usize::from(*data.get(24)?);
    if size < NUMBER.end {
        return None;
    }
    let records = data.get(start..)?.chunks_exact(size);
    Some(records.take(le_u32(data, 0)?).map(team_name).collect())
}

/// A team's name, with the number of a club's second and further teams.
fn team_name(record: &[u8]) -> Option<String> {
    let bytes = record[NAME].split(|&b| b == 0).next()?;
    let name = super::cp1252::decode(bytes);
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    match le_u32(record, NUMBER.start)? {
        number @ 2..=99 => Some(format!("{name} {number}")),
        _ => Some(name.to_string()),
    }
}

impl TeamIndex {
    pub fn open_maybe(stem: &Path) -> Result<Self> {
        let none = Self {
            names: Vec::new(),
            games: None,
        };
        let (index, games) = (stem.with_extension("cbe"), stem.with_extension("cbj"));
        if !index.exists() || !games.exists() {
            return Ok(none);
        }
        let Some(names) = read_names(&std::fs::read(index)?) else {
            return Ok(none);
        };
        let file = std::fs::File::open(games)?;
        // SAFETY: the map is read-only, like those of the other files; the
        // database isn't expected to change while it is open.
        let map = unsafe { memmap2::Mmap::map(&file)? };
        let games = le_u32(&map, 4)
            .filter(|&size| size >= 8)
            .map(|size| (map, size));
        Ok(Self { names, games })
    }

    /// The teams of White and Black in a CBH record.
    pub fn of_game(&self, idx: usize) -> [Option<&str>; 2] {
        let ids = self.games.as_ref().and_then(|(data, size)| {
            let at = idx.checked_mul(*size)?.checked_add(CBJ_HEADER_SIZE)?;
            data.get(at..at + 8)
        });
        let Some(ids) = ids else {
            return [None, None];
        };
        // -1 stands for no team and is past the end of any index.
        [&ids[..4], &ids[4..]].map(|id| {
            let id = u32::from_be_bytes(id.try_into().ok()?);
            self.names.get(usize::try_from(id).ok()?)?.as_deref()
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Writes the two team files for `teams` (name, number) and the ids of
    /// White's and Black's team in each record.
    pub(in crate::chessbase::classic) fn write_teams(
        stem: &Path,
        teams: &[(&[u8], u32)],
        games: &[[i32; 2]],
    ) {
        // The sizes in Mega Database 2010.
        let mut index = vec![0u8; CBE_HEADER_SIZE + 4];
        index[..4].copy_from_slice(&(teams.len() as u32).to_le_bytes());
        index[12] = 63;
        index[24] = 4;
        for (name, number) in teams {
            let mut record = [0u8; 72];
            record[NAME][..name.len()].copy_from_slice(name);
            record[NUMBER].copy_from_slice(&number.to_le_bytes());
            index.extend_from_slice(&record);
        }
        std::fs::write(stem.with_extension("cbe"), index).unwrap();
        let mut data = vec![0u8; CBJ_HEADER_SIZE];
        data[4] = 78;
        for [white, black] in games {
            let mut record = [0u8; 78];
            record[..4].copy_from_slice(&white.to_be_bytes());
            record[4..8].copy_from_slice(&black.to_be_bytes());
            data.extend_from_slice(&record);
        }
        std::fs::write(stem.with_extension("cbj"), data).unwrap();
    }

    #[test]
    fn games_name_their_teams() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("teams");
        let missing = TeamIndex::open_maybe(&stem).unwrap();
        assert_eq!(missing.of_game(0), [None, None]);

        let teams: [(&[u8], u32); 4] = [
            (b"L\xfcbecker SV", 0),
            (b"Poland", 1),
            (b"Poland", 2),
            (b"", 0),
        ];
        write_teams(&stem, &teams, &[[-1, -1], [0, 2], [1, 3], [4, 1]]);
        let index = TeamIndex::open_maybe(&stem).unwrap();
        assert_eq!(index.of_game(0), [None, None]);
        assert_eq!(index.of_game(1), [Some("Lübecker SV"), Some("Poland 2")]);
        assert_eq!(index.of_game(2), [Some("Poland"), None]);
        assert_eq!(index.of_game(3), [None, Some("Poland")]);
        assert_eq!(index.of_game(4), [None, None]);
    }

    #[test]
    fn damaged_files_only_cost_the_teams() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("teams");
        for bytes in [&b""[..], &[0xff; 20], &[0xff; 90]] {
            write_teams(&stem, &[(b"Poland", 0)], &[[0, 0]]);
            std::fs::write(stem.with_extension("cbe"), bytes).unwrap();
            let index = TeamIndex::open_maybe(&stem).unwrap();
            assert_eq!(index.of_game(0), [None, None]);
            write_teams(&stem, &[(b"Poland", 0)], &[[0, 0]]);
            std::fs::write(stem.with_extension("cbj"), bytes).unwrap();
            let index = TeamIndex::open_maybe(&stem).unwrap();
            assert_eq!(index.of_game(0), [None, None]);
        }
    }
}
