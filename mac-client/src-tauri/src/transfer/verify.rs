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

/// Parses an HTTP `Range: bytes=start-end` header and returns `(start, length)`
/// clamped to `max_chunk` and bounded by `total_size` when known.
pub fn parse_http_range(
    range_header: &str,
    total_size: u64,
    max_chunk: u64,
) -> Result<(u64, u32), String> {
    let spec = range_header
        .trim()
        .strip_prefix("bytes=")
        .unwrap_or("0-")
        .split(',')
        .next()
        .unwrap_or("0-")
        .trim();

    let mut parts = spec.splitn(2, '-');
    let start_str = parts.next().unwrap_or("").trim();
    let end_str = parts.next().unwrap_or("").trim();

    let start: u64 = if start_str.is_empty() {
        let suffix: u64 = end_str
            .parse()
            .map_err(|_| "Invalid range suffix".to_string())?;
        if total_size > 0 {
            total_size.saturating_sub(suffix)
        } else {
            0
        }
    } else {
        start_str
            .parse()
            .map_err(|_| "Invalid range start".to_string())?
    };

    if total_size > 0 && start >= total_size {
        return Err(format!("Range start {start} exceeds file size {total_size}"));
    }

    let requested_end = if !end_str.is_empty() && !start_str.is_empty() {
        let end: u64 = end_str
            .parse()
            .map_err(|_| "Invalid range end".to_string())?;
        if end < start {
            return Err("Range end precedes start".to_string());
        }
        if total_size > 0 {
            end.min(total_size - 1)
        } else {
            end
        }
    } else if total_size > 0 {
        total_size - 1
    } else {
        start.saturating_add(max_chunk.saturating_sub(1))
    };

    let len = requested_end
        .saturating_sub(start)
        .saturating_add(1)
        .min(max_chunk) as u32;
    Ok((start, len))
}

pub fn mime_type_for_path(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" | "heif" => "image/heic",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}
