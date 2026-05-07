use std::collections::{BinaryHeap, HashSet};
use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::{format, Result};

type SegmentId = u32;

#[repr(C)]
struct IdxEntry {
    hash: u64,
    offset: u64,
    count: u32,
    _pad: u32,
}

const IDX_ENTRY_SIZE: usize = std::mem::size_of::<IdxEntry>();
const POSTING_SIZE: u64 = 8;
const CHUNK_SIZE: usize = 500_000;
const CHUNK_HEADER_SIZE: u8 = 0xCC;

pub struct PositionIndex {
    dir: PathBuf,
    segments: Vec<SegmentId>,
}

impl PositionIndex {
    pub fn open(db_path: &Path) -> Result<Self> {
        let dir = db_path.join("positions");
        fs::create_dir_all(&dir)?;

        let segments = Self::read_manifest(&dir)?;
        Self::cleanup_orphaned_segments(&dir, &segments)?;

        Ok(Self { dir, segments })
    }

    fn manifest_path(dir: &Path) -> PathBuf {
        dir.join("manifest")
    }

    fn read_manifest(dir: &Path) -> Result<Vec<SegmentId>> {
        let manifest_path = Self::manifest_path(dir);
        if !manifest_path.exists() {
            return Ok(Vec::new());
        }

        let content = fs::read_to_string(&manifest_path)?;
        let mut segments = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(id) = Self::parse_segment_name(trimmed) {
                segments.push(id);
            }
        }

        Ok(segments)
    }

    fn write_manifest(&self, segments: &[SegmentId]) -> Result<()> {
        let manifest_path = Self::manifest_path(&self.dir);
        let tmp_path = self.dir.join("manifest.tmp");

        let mut content = String::new();
        content.push_str("# segment manifest\n");
        for &id in segments {
            content.push_str(&format!("seg_{id:05}\n"));
        }

        fs::write(&tmp_path, &content)?;
        fs::rename(&tmp_path, &manifest_path)?;

        Ok(())
    }

    fn check_header(f: &mut File, file_type: &str) -> Result<()> {
        let mut buf = [0u8; format::HEADER_SIZE];
        f.read_exact(&mut buf)?;

        let magic = &buf[0..4];
        let version = u16::from_le_bytes(buf[4..6].try_into().unwrap());

        if magic != &format::MAGIC {
            return Err(crate::ChessBrowserError::InvalidFormat(
                format!("segment {} is not a valid chess browser segment", file_type),
            ));
        }
        if version != format::CURRENT_VERSION {
            return Err(crate::ChessBrowserError::IncompatibleVersion {
                found: version,
                supported: format::CURRENT_VERSION,
            });
        }

        Ok(())
    }

    fn write_header(f: &mut File) -> Result<()> {
        use std::io::Write;
        f.write_all(&format::MAGIC)?;
        f.write_all(&format::CURRENT_VERSION.to_le_bytes())?;
        f.write_all(&format::RESERVED.to_le_bytes())?;
        f.flush()?;
        Ok(())
    }

    fn parse_segment_name(name: &str) -> Option<SegmentId> {
        let prefix = "seg_";
        if !name.starts_with(prefix) {
            return None;
        }
        let num_str = &name[prefix.len()..];
        num_str.parse::<SegmentId>().ok()
    }

    fn segment_idx_path(&self, id: SegmentId) -> PathBuf {
        self.dir.join(format!("seg_{id:05}.idx"))
    }

    fn segment_dat_path(&self, id: SegmentId) -> PathBuf {
        self.dir.join(format!("seg_{id:05}.dat"))
    }

    fn cleanup_orphaned_segments(dir: &Path, live_segments: &[SegmentId]) -> Result<()> {
        let live_set: HashSet<_> = live_segments.iter().cloned().collect();

        if !dir.exists() {
            return Ok(());
        }

        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();

            if let Some(stem) = path.file_stem() {
                let stem_str = stem.to_string_lossy();
                if let Some(id) = Self::parse_segment_name(&stem_str) {
                    if !live_set.contains(&id) {
                        fs::remove_file(&path)?;
                    }
                }
            }
        }

        Ok(())
    }

    pub fn build(&mut self, postings: &[(u64, u32, u32)]) -> Result<()> {
        self.append_segment(postings)
    }

    pub fn append_segment(&mut self, postings: &[(u64, u32, u32)]) -> Result<()> {
        let seg_id = self.segments.iter().max().map(|&id| id + 1).unwrap_or(0);
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        if postings.is_empty() {
            File::create(&idx_path)?;
            File::create(&dat_path)?;
        } else {
            let temp_dir = self.dir.join("chunks");
            fs::create_dir_all(&temp_dir)?;

            let mut chunk_paths = Vec::new();
            let mut buffer = Vec::with_capacity(CHUNK_SIZE);

            for (i, p) in postings.iter().enumerate() {
                buffer.push(*p);
                if buffer.len() >= CHUNK_SIZE || i == postings.len() - 1 {
                    buffer.sort_by_key(|p| p.0);
                    let path = self.spill_chunk(&buffer, &temp_dir, chunk_paths.len())?;
                    chunk_paths.push(path);
                    buffer.clear();
                }
            }

            self.merge_chunks_to(&chunk_paths, &dat_path, &idx_path)?;

            fs::remove_dir_all(&temp_dir)?;
        }

        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;

        Ok(())
    }

    fn spill_chunk(
        &self,
        chunk: &[(u64, u32, u32)],
        temp_dir: &Path,
        idx: usize,
    ) -> Result<PathBuf> {
        let path = temp_dir.join(format!("chunk_{idx:06}.bin"));
        let mut f = BufWriter::new(File::create(&path)?);

        f.write_all(&[CHUNK_HEADER_SIZE])?;
        f.write_all(&(chunk.len() as u32).to_le_bytes())?;

        for &(hash, game_id, ply) in chunk {
            f.write_all(&hash.to_le_bytes())?;
            f.write_all(&game_id.to_le_bytes())?;
            f.write_all(&ply.to_le_bytes())?;
        }

        f.flush()?;
        Ok(path)
    }

    fn merge_chunks_to(
        &self,
        chunk_paths: &[PathBuf],
        dat_path: &Path,
        idx_path: &Path,
    ) -> Result<()> {
        let mut dat_file = File::create(dat_path)?;
        Self::write_header(&mut dat_file)?;
        let mut dat = BufWriter::new(dat_file);

        struct ChunkState {
            reader: BufReader<File>,
            remaining: u32,
            current_hash: u64,
            current_game_id: u32,
            current_ply: u32,
        }

        impl PartialEq for ChunkState {
            fn eq(&self, other: &Self) -> bool {
                self.current_hash == other.current_hash
            }
        }
        impl Eq for ChunkState {}

        impl PartialOrd for ChunkState {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for ChunkState {
            fn cmp(&self, other: &Self) -> Ordering {
                other.current_hash.cmp(&self.current_hash)
            }
        }

        let mut heap = BinaryHeap::new();

        for path in chunk_paths {
            let mut file = BufReader::new(File::open(path)?);
            let mut header = [0u8; 1];
            file.read_exact(&mut header)?;
            let mut count_bytes = [0u8; 4];
            file.read_exact(&mut count_bytes)?;
            let count = u32::from_le_bytes(count_bytes);

            let mut hash_bytes = [0u8; 8];
            file.read_exact(&mut hash_bytes)?;
            let mut gid_bytes = [0u8; 4];
            file.read_exact(&mut gid_bytes)?;
            let mut ply_bytes = [0u8; 4];
            file.read_exact(&mut ply_bytes)?;

            heap.push(ChunkState {
                reader: file,
                remaining: count - 1,
                current_hash: u64::from_le_bytes(hash_bytes),
                current_game_id: u32::from_le_bytes(gid_bytes),
                current_ply: u32::from_le_bytes(ply_bytes),
            });
        }

        let mut idx_entries: Vec<IdxEntry> = Vec::new();
        let mut current_group_hash: Option<u64> = None;
        let mut current_offset: u64 = 0;
        let mut group_count: u32 = 0;

        let mut posting_buf = [0u8; 8];

        while let Some(mut state) = heap.pop() {
            let hash = state.current_hash;

            if current_group_hash != Some(hash) {
                if let Some(h) = current_group_hash {
                    idx_entries.push(IdxEntry {
                        hash: h,
                        offset: current_offset,
                        count: group_count,
                        _pad: 0,
                    });
                    current_offset += group_count as u64 * POSTING_SIZE;
                }
                current_group_hash = Some(hash);
                group_count = 0;
            }

            posting_buf[0..4].copy_from_slice(&state.current_game_id.to_le_bytes());
            posting_buf[4..8].copy_from_slice(&state.current_ply.to_le_bytes());
            dat.write_all(&posting_buf)?;
            group_count += 1;

            if state.remaining > 0 {
                let mut hash_bytes = [0u8; 8];
                state.reader.read_exact(&mut hash_bytes)?;
                let mut gid_bytes = [0u8; 4];
                state.reader.read_exact(&mut gid_bytes)?;
                let mut ply_bytes = [0u8; 4];
                state.reader.read_exact(&mut ply_bytes)?;

                state.current_hash = u64::from_le_bytes(hash_bytes);
                state.current_game_id = u32::from_le_bytes(gid_bytes);
                state.current_ply = u32::from_le_bytes(ply_bytes);
                state.remaining -= 1;
                heap.push(state);
            }
        }

        if let Some(h) = current_group_hash {
            idx_entries.push(IdxEntry {
                hash: h,
                offset: current_offset,
                count: group_count,
                _pad: 0,
            });
        }

        dat.flush()?;

        let mut idx_file = File::create(idx_path)?;
        Self::write_header(&mut idx_file)?;
        let mut idx = BufWriter::new(idx_file);
        for entry in &idx_entries {
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    entry as *const IdxEntry as *const u8,
                    IDX_ENTRY_SIZE,
                )
            };
            idx.write_all(bytes)?;
        }
        idx.flush()?;

        Ok(())
    }

    pub fn query(&self, hash: u64) -> Result<Vec<(u32, u32)>> {
        let mut results = Vec::new();

        for &seg_id in &self.segments {
            results.extend(self.query_segment(seg_id, hash)?);
        }

        Ok(results)
    }

    fn query_segment(&self, seg_id: SegmentId, hash: u64) -> Result<Vec<(u32, u32)>> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        if !idx_path.exists() || !dat_path.exists() {
            return Ok(Vec::new());
        }

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index")?;

        let idx_len = idx_file.metadata()?.len();
        if idx_len == 0 {
            return Ok(Vec::new());
        }
        let entry_count = (idx_len as usize - format::HEADER_SIZE) / IDX_ENTRY_SIZE;

        let mut reader = BufReader::new(idx_file);
        let header_offset = format::HEADER_SIZE as u64;
        let mut lo = 0;
        let mut hi = entry_count;

        while lo < hi {
            let mid = (lo + hi) / 2;
            let offset = header_offset + (mid * IDX_ENTRY_SIZE) as u64;
            reader.seek(SeekFrom::Start(offset))?;
            let mut buf = [0u8; IDX_ENTRY_SIZE];
            reader.read_exact(&mut buf)?;
            let mid_hash = u64::from_le_bytes(buf[0..8].try_into().unwrap());
            if mid_hash < hash {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        let entry_offset = header_offset + (lo * IDX_ENTRY_SIZE) as u64;
        reader.seek(SeekFrom::Start(entry_offset))?;
        let mut buf = [0u8; IDX_ENTRY_SIZE];
        reader.read_exact(&mut buf)?;
        let entry_hash = u64::from_le_bytes(buf[0..8].try_into().unwrap());
        let data_offset = u64::from_le_bytes(buf[8..16].try_into().unwrap());
        let count = u32::from_le_bytes(buf[16..20].try_into().unwrap());

        if entry_hash != hash {
            return Ok(Vec::new());
        }

        let mut dat_file = File::open(&dat_path)?;
        Self::check_header(&mut dat_file, "segment data")?;
        let mut dat = BufReader::new(dat_file);
        let mut results = Vec::with_capacity(count as usize);
        dat.seek(SeekFrom::Start(data_offset))?;

        let mut posting_buf = [0u8; 8];
        for _ in 0..count {
            dat.read_exact(&mut posting_buf)?;
            let game_id = u32::from_le_bytes(posting_buf[0..4].try_into().unwrap());
            let ply = u32::from_le_bytes(posting_buf[4..8].try_into().unwrap());
            results.push((game_id, ply));
        }

        Ok(results)
    }
}
