//! Byte-for-byte file comparison. Never opens online-only (dataless) files: reading them
//! would make the cloud provider download them.

use std::fs::{File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::path::Path;

const SF_DATALESS: u32 = 0x4000_0000;
const CHUNK: usize = 256 * 1024;
/// Bytes compared at the start and end before a full comparison (cheap rejection).
const EDGE: u64 = 64 * 1024;

pub fn is_dataless(meta: &Metadata) -> bool {
    meta.st_flags() & SF_DATALESS != 0
}

/// Counts bytes read so callers can enforce a budget.
#[derive(Debug, Default)]
pub struct ReadBudget {
    pub used: u64,
    pub limit: u64,
}

impl ReadBudget {
    pub fn new(limit: u64) -> Self {
        Self { used: 0, limit }
    }
    pub fn exhausted(&self) -> bool {
        self.used >= self.limit
    }
}

fn read_exact_at(file: &mut File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(buf)
}

fn open_local(path: &Path) -> io::Result<(File, u64)> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    if is_dataless(&meta) {
        return Err(io::Error::other("online-only file; not downloaded"));
    }
    Ok((File::open(path)?, meta.len()))
}

/// True if both files exist locally and have identical bytes.
/// Errors for online-only files, special files, or read failures.
pub fn same_content(a: &Path, b: &Path, budget: &mut ReadBudget) -> io::Result<bool> {
    let (mut fa, la) = open_local(a)?;
    let (mut fb, lb) = open_local(b)?;
    if la != lb {
        return Ok(false);
    }
    if la == 0 {
        return Ok(true);
    }
    // Quick check: start and end.
    let edge = EDGE.min(la);
    let mut ba = vec![0u8; usize::try_from(edge).unwrap_or(CHUNK)];
    let mut bb = vec![0u8; ba.len()];
    for offset in [0, la - edge] {
        read_exact_at(&mut fa, offset, &mut ba)?;
        read_exact_at(&mut fb, offset, &mut bb)?;
        budget.used += 2 * edge;
        if ba != bb {
            return Ok(false);
        }
    }
    if la <= 2 * edge {
        return Ok(true);
    }
    // Full comparison.
    fa.seek(SeekFrom::Start(0))?;
    fb.seek(SeekFrom::Start(0))?;
    let mut ca = vec![0u8; CHUNK];
    let mut cb = vec![0u8; CHUNK];
    let mut remaining = la;
    while remaining > 0 {
        let n = usize::try_from(remaining.min(CHUNK as u64)).unwrap_or(CHUNK);
        fa.read_exact(&mut ca[..n])?;
        fb.read_exact(&mut cb[..n])?;
        budget.used += 2 * n as u64;
        if ca[..n] != cb[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn identical_and_different_files() {
        let dir = tempfile::tempdir().unwrap();
        let big: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let c = dir.path().join("c");
        write(&a, &big);
        write(&b, &big);
        let mut changed = big.clone();
        changed[500_000] ^= 1; // differs only in the middle: needs the full pass
        write(&c, &changed);
        let mut budget = ReadBudget::new(u64::MAX);
        assert!(same_content(&a, &b, &mut budget).unwrap());
        assert!(!same_content(&a, &c, &mut budget).unwrap());
        assert!(budget.used >= 2_000_000);
    }

    #[test]
    fn size_and_edge_differences_are_cheap() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        write(&a, &vec![1u8; 500_000]);
        let mut other = vec![1u8; 500_000];
        other[0] = 2;
        write(&b, &other);
        let mut budget = ReadBudget::new(u64::MAX);
        assert!(!same_content(&a, &b, &mut budget).unwrap());
        assert!(budget.used <= 2 * EDGE, "rejected at the first edge");
        let short = dir.path().join("short");
        write(&short, b"x");
        assert!(!same_content(&a, &short, &mut budget).unwrap());
    }

    #[test]
    fn empty_files_are_equal_and_dirs_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        write(&a, b"");
        write(&b, b"");
        let mut budget = ReadBudget::new(u64::MAX);
        assert!(same_content(&a, &b, &mut budget).unwrap());
        assert!(same_content(&a, dir.path(), &mut budget).is_err());
        assert!(same_content(&a, &dir.path().join("missing"), &mut budget).is_err());
    }
}
