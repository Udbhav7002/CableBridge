use anyhow::{anyhow, Result};
use filetime::FileTime;
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
    Ask,
    Replace,
    Skip,
    KeepBoth,
}

/// Filter out macOS metadata junk before uploading to Android.
pub fn is_macos_junk(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._") || name == ".Spotlight-V100" || name == ".Trashes"
}

pub fn part_path_for(dest: &Path) -> PathBuf {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("transfer");
    parent.join(format!(".{file_name}.part"))
}

pub fn resolve_keep_both(dest: &Path) -> PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = dest.extension().and_then(|e| e.to_str());

    let mut idx = 1usize;
    loop {
        let candidate_name = match (idx, ext) {
            (1, Some(e)) => format!("{stem} - Copy.{e}"),
            (1, None) => format!("{stem} - Copy"),
            (n, Some(e)) => format!("{stem} - Copy ({n}).{e}"),
            (n, None) => format!("{stem} - Copy ({n})"),
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
        idx += 1;
    }
}

/// Verifies byte count, xxHash64, calls sync_all(), restores mtime, and atomically renames .part -> dest.
pub fn commit_part_file(
    part_path: &Path,
    dest_path: &Path,
    expected_size: u64,
    actual_size: u64,
    expected_hash: u64,
    actual_hash: u64,
    mtime_ms: i64,
) -> Result<()> {
    if actual_size != expected_size {
        let _ = std::fs::remove_file(part_path);
        return Err(anyhow!(
            "Size mismatch for {}: expected {expected_size}, got {actual_size}",
            dest_path.display()
        ));
    }
    if actual_hash != expected_hash {
        let _ = std::fs::remove_file(part_path);
        return Err(anyhow!(
            "xxHash64 mismatch for {}: expected {expected_hash:#x}, got {actual_hash:#x}",
            dest_path.display()
        ));
    }

    let file = File::open(part_path)?;
    file.sync_all()?;
    drop(file);

    if mtime_ms > 0 {
        let secs = mtime_ms / 1000;
        let nanos = ((mtime_ms % 1000) * 1_000_000) as u32;
        let _ = filetime::set_file_mtime(part_path, FileTime::from_unix_time(secs, nanos));
    }

    std::fs::rename(part_path, dest_path)?;
    Ok(())
}

pub fn xxh64_bytes(data: &[u8]) -> u64 {
    xxhash_rust::xxh64::xxh64(data, 0)
}
