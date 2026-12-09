use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Mutex;

/// 2-tier local thumbnail cache (L1 RAM LRU 500 items + L2 Disk Cache)
/// backing the `phone-thumb://` custom URI protocol.
pub struct ThumbCache {
    l1: Mutex<LruCache<String, Vec<u8>>>,
    l2_dir: PathBuf,
}

impl ThumbCache {
    pub fn new(app_id: &str) -> Self {
        let l2_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(app_id)
            .join("thumbs");
        let _ = std::fs::create_dir_all(&l2_dir);
        Self {
            l1: Mutex::new(LruCache::new(NonZeroUsize::new(500).unwrap())),
            l2_dir,
        }
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        if let Ok(mut guard) = self.l1.lock() {
            if let Some(hit) = guard.get(key) {
                return Some(hit.clone());
            }
        }
        let disk_path = self.l2_dir.join(format!("{key}.webp"));
        if let Ok(bytes) = std::fs::read(&disk_path) {
            if let Ok(mut guard) = self.l1.lock() {
                guard.put(key.to_string(), bytes.clone());
            }
            return Some(bytes);
        }
        None
    }

    pub fn put(&self, key: &str, bytes: Vec<u8>) {
        let disk_path = self.l2_dir.join(format!("{key}.webp"));
        let _ = std::fs::write(&disk_path, &bytes);
        if let Ok(mut guard) = self.l1.lock() {
            guard.put(key.to_string(), bytes);
        }
    }
}
