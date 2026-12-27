use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

const DEFAULT_MAX_DISK_BYTES: u64 = 500 * 1024 * 1024; // 500 MB L2 disk cap

/// 2-tier local thumbnail cache (L1 RAM LRU 500 items + bounded L2 Disk Cache)
/// backing the `phone-thumb://` custom URI protocol.
pub struct ThumbCache {
    l1: Mutex<LruCache<String, Vec<u8>>>,
    l2_dir: PathBuf,
    max_disk_bytes: u64,
    write_lock: Mutex<()>,
}

impl ThumbCache {
    pub fn new(app_id: &str) -> Self {
        let l2_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(app_id)
            .join("thumbs");
        Self::new_at_dir(l2_dir, DEFAULT_MAX_DISK_BYTES)
    }

    pub fn new_at_dir(l2_dir: PathBuf, max_disk_bytes: u64) -> Self {
        let _ = std::fs::create_dir_all(&l2_dir);
        let cache = Self {
            l1: Mutex::new(LruCache::new(NonZeroUsize::new(500).unwrap())),
            l2_dir,
            max_disk_bytes,
            write_lock: Mutex::new(()),
        };
        cache.evict_l2_if_needed();
        cache
    }

    pub fn sanitize_key(key: &str) -> String {
        let cleaned: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = cleaned.trim_start_matches('.');
        if trimmed.is_empty() {
            "thumb".to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let safe_key = Self::sanitize_key(key);
        if let Ok(mut guard) = self.l1.lock() {
            if let Some(hit) = guard.get(&safe_key) {
                return Some(hit.clone());
            }
        }
        let disk_path = self.l2_dir.join(format!("{safe_key}.webp"));
        if let Ok(bytes) = std::fs::read(&disk_path) {
            if let Ok(mut guard) = self.l1.lock() {
                guard.put(safe_key, bytes.clone());
            }
            return Some(bytes);
        }
        None
    }

    pub fn put(&self, key: &str, bytes: Vec<u8>) {
        let safe_key = Self::sanitize_key(key);
        let disk_path = self.l2_dir.join(format!("{safe_key}.webp"));
        let tmp_path = self.l2_dir.join(format!("{safe_key}.{}.tmp", std::process::id()));

        if let Ok(_guard) = self.write_lock.lock() {
            if std::fs::write(&tmp_path, &bytes).is_ok()
                && std::fs::rename(&tmp_path, &disk_path).is_err()
            {
                let _ = std::fs::remove_file(&tmp_path);
                let _ = std::fs::write(&disk_path, &bytes);
            }
            self.evict_l2_if_needed();
        }

        if let Ok(mut guard) = self.l1.lock() {
            guard.put(safe_key, bytes);
        }
    }

    fn evict_l2_if_needed(&self) {
        let Ok(read_dir) = std::fs::read_dir(&self.l2_dir) else {
            return;
        };
        let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0u64;

        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("webp") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let len = meta.len();
                    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    total_bytes += len;
                    entries.push((path, len, modified));
                }
            }
        }

        if total_bytes <= self.max_disk_bytes {
            return;
        }

        entries.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in entries {
            if total_bytes <= self.max_disk_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }
}
