use crate::transfer::verify::resolve_keep_both;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime_ms: i64,
}

pub fn default_mac_home() -> String {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/Users"))
        .to_string_lossy()
        .to_string()
}

pub fn list_local_dir(
    path: &str,
    sort_by: &str,
    sort_desc: bool,
    show_hidden: bool,
) -> Result<Vec<LocalEntry>> {
    let target = if path.is_empty() {
        default_mac_home()
    } else {
        path.to_string()
    };

    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&target)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        entries.push(LocalEntry {
            name,
            path: entry.path().to_string_lossy().to_string(),
            is_dir,
            size,
            mtime_ms,
        });
    }

    entries.sort_by(|a, b| {
        let dir_cmp = b.is_dir.cmp(&a.is_dir);
        if dir_cmp != std::cmp::Ordering::Equal {
            return dir_cmp;
        }
        let ord = match sort_by {
            "size" => a.size.cmp(&b.size),
            "mtime" => a.mtime_ms.cmp(&b.mtime_ms),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if sort_desc {
            ord.reverse()
        } else {
            ord
        }
    });

    Ok(entries)
}

fn ensure_not_self_contained(src: &Path, target: &Path) -> Result<()> {
    let src_canon = src.canonicalize().unwrap_or_else(|_| src.to_path_buf());
    let target_parent = target
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or_else(|| target.to_path_buf());
    if src.is_dir() && (target_parent == src_canon || target_parent.starts_with(&src_canon)) {
        return Err(anyhow!(
            "Cannot move or copy folder '{}' inside itself",
            src.display()
        ));
    }
    Ok(())
}

pub fn copy_local_items(sources: &[String], dest_dir: &str) -> Result<usize> {
    let dest_root = Path::new(dest_dir);
    std::fs::create_dir_all(dest_root)?;
    let mut count = 0;

    for src_str in sources {
        let src = Path::new(src_str);
        if !src.exists() {
            continue;
        }
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("Invalid source filename"))?;
        let mut target = dest_root.join(name);
        ensure_not_self_contained(src, &target)?;
        if target.exists() {
            target = resolve_keep_both(&target);
        }
        copy_recursive(src, &target)?;
        count += 1;
    }
    Ok(count)
}

pub fn move_local_items(sources: &[String], dest_dir: &str) -> Result<Vec<(String, String)>> {
    let dest_root = Path::new(dest_dir);
    std::fs::create_dir_all(dest_root)?;
    let mut moved = Vec::new();

    for src_str in sources {
        let src = Path::new(src_str);
        if !src.exists() {
            continue;
        }
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("Invalid source filename"))?;
        let mut target = dest_root.join(name);
        ensure_not_self_contained(src, &target)?;
        if target == src {
            continue;
        }
        if target.exists() {
            target = resolve_keep_both(&target);
        }
        if std::fs::rename(src, &target).is_err() {
            copy_recursive(src, &target)?;
            if src.is_dir() {
                std::fs::remove_dir_all(src)?;
            } else {
                std::fs::remove_file(src)?;
            }
        }
        moved.push((src_str.clone(), target.to_string_lossy().to_string()));
    }
    Ok(moved)
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}
