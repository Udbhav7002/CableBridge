use crate::transfer::verify::{
    commit_part_file, is_macos_junk, part_path_for, resolve_keep_both, ConflictPolicy,
};
use crate::usb::client::{
    read_frame, write_frame, UsbBinaryClient, FLAG_END_OF_STREAM, FLAG_ERROR, OP_BATCH_PULL,
    OP_BATCH_PUSH,
};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::mpsc;
use xxhash_rust::xxh64::Xxh64;

const CHUNK_SIZE: usize = 2 * 1024 * 1024; // 2 MB
const RING_SLOTS: usize = 8; // 8 * 2 MB = 16 MB ring buffer
const PROGRESS_THROTTLE: Duration = Duration::from_millis(40); // ~25 Hz max IPC rate

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub id: String,
    pub direction: String, // "pull" | "push"
    pub current_file: String,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub mb_per_sec: f64,
    pub status: String, // "running" | "completed" | "cancelled" | "error"
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PullSpec {
    pub android_path: String,
    pub mac_dest_path: PathBuf,
    pub expected_size: u64,
}

#[derive(Debug, Clone)]
pub struct PushSpec {
    pub mac_source_path: PathBuf,
    pub android_dest_path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub is_dir: bool,
}

enum RingMsg {
    StartFile {
        index: usize,
        dest_path: PathBuf,
        part_path: PathBuf,
        total_len: u64,
        mtime_ms: i64,
    },
    Chunk(Vec<u8>),
    EndFile {
        expected_hash: u64,
    },
}

pub fn resolve_pull_specs(
    specs: Vec<PullSpec>,
    conflict_policy: ConflictPolicy,
) -> Result<Vec<PullSpec>> {
    let mut filtered_specs = Vec::with_capacity(specs.len());
    for mut spec in specs {
        if spec.mac_dest_path.exists() {
            match conflict_policy {
                ConflictPolicy::Ask => {
                    let name = spec
                        .mac_dest_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    return Err(anyhow!("CONFLICT:{name}"));
                }
                ConflictPolicy::Skip => continue,
                ConflictPolicy::KeepBoth => {
                    spec.mac_dest_path = resolve_keep_both(&spec.mac_dest_path);
                }
                ConflictPolicy::Replace => {}
            }
        }
        filtered_specs.push(spec);
    }
    Ok(filtered_specs)
}

pub async fn execute_batch_pull<F>(
    client: Arc<UsbBinaryClient>,
    transfer_id: String,
    specs: Vec<PullSpec>,
    conflict_policy: ConflictPolicy,
    delete_source_after_commit: bool,
    cancel_flag: Arc<AtomicBool>,
    on_progress: F,
) -> Result<usize>
where
    F: Fn(TransferProgress) + Send + Sync + 'static,
{
    if specs.is_empty() {
        return Ok(0);
    }

    let filtered_specs = resolve_pull_specs(specs, conflict_policy)?;
    if filtered_specs.is_empty() {
        return Ok(0);
    }

    let total_files = filtered_specs.len();
    let total_bytes: u64 = filtered_specs.iter().map(|s| s.expected_size).sum();

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct PullReqItem<'a> {
        path: &'a str,
        resume_offset: u64,
    }
    #[derive(Serialize)]
    struct PullManifest<'a> {
        items: Vec<PullReqItem<'a>>,
    }

    let manifest = PullManifest {
        items: filtered_specs
            .iter()
            .map(|s| PullReqItem {
                path: s.android_path.as_str(),
                resume_offset: 0,
            })
            .collect(),
    };
    let manifest_bytes = rmp_serde::to_vec_named(&manifest)?;

    let mut bulk = client.open_bulk_channel().await?;
    write_frame(&mut bulk, OP_BATCH_PULL, 0, &manifest_bytes).await?;

    // Bounded 16 MB ring buffer decoupling USB reads from APFS writes
    let (tx, mut rx) = mpsc::channel::<RingMsg>(RING_SLOTS);
    let specs_for_writer = filtered_specs.clone();
    let on_progress = Arc::new(on_progress);
    let progress_cb = Arc::clone(&on_progress);
    let tid = transfer_id.clone();
    let start_time = Instant::now();

    let writer_handle = tokio::task::spawn_blocking(move || -> Result<Vec<String>> {
        let mut committed_android_sources = Vec::new();
        let mut current_file: Option<File> = None;
        let mut current_part: Option<PathBuf> = None;
        let mut current_dest: Option<PathBuf> = None;
        let mut current_total = 0u64;
        let mut current_written = 0u64;
        let mut current_mtime = 0i64;
        let mut current_index = 0usize;
        let mut hasher = Xxh64::new(0);
        let mut bytes_done_all = 0u64;
        let mut files_done = 0usize;
        let mut last_emit = Instant::now() - PROGRESS_THROTTLE;

        while let Some(msg) = rx.blocking_recv() {
            match msg {
                RingMsg::StartFile {
                    index,
                    dest_path,
                    part_path,
                    total_len,
                    mtime_ms,
                } => {
                    if let Some(parent) = dest_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let f = File::create(&part_path)?;
                    if total_len > 0 {
                        let _ = f.set_len(total_len);
                    }
                    current_file = Some(f);
                    current_part = Some(part_path);
                    current_dest = Some(dest_path);
                    current_total = total_len;
                    current_written = 0;
                    current_mtime = mtime_ms;
                    current_index = index;
                    hasher = Xxh64::new(0);
                }
                RingMsg::Chunk(data) => {
                    if let Some(f) = current_file.as_mut() {
                        if let Err(err) = f.write_all(&data) {
                            drop(current_file.take());
                            if let Some(part) = current_part.take() {
                                let _ = std::fs::remove_file(part);
                            }
                            return Err(err.into());
                        }
                        hasher.update(&data);
                        current_written += data.len() as u64;
                        bytes_done_all += data.len() as u64;

                        if last_emit.elapsed() >= PROGRESS_THROTTLE {
                            last_emit = Instant::now();
                            let elapsed = start_time.elapsed().as_secs_f64().max(0.001);
                            let mb_s = (bytes_done_all as f64 / (1024.0 * 1024.0)) / elapsed;
                            let fname = current_dest
                                .as_ref()
                                .and_then(|p| p.file_name())
                                .and_then(|n| n.to_str())
                                .unwrap_or("")
                                .to_string();

                            progress_cb(TransferProgress {
                                id: tid.clone(),
                                direction: "pull".to_string(),
                                current_file: fname,
                                files_done,
                                files_total: total_files,
                                bytes_done: bytes_done_all,
                                bytes_total: total_bytes.max(bytes_done_all),
                                mb_per_sec: mb_s,
                                status: "running".to_string(),
                                error: None,
                            });
                        }
                    }
                }
                RingMsg::EndFile { expected_hash } => {
                    drop(current_file.take());
                    let part = current_part.take().ok_or_else(|| anyhow!("Missing .part path"))?;
                    let dest = current_dest.take().ok_or_else(|| anyhow!("Missing destination path"))?;
                    let actual_hash = hasher.digest();

                    commit_part_file(
                        &part,
                        &dest,
                        current_total,
                        current_written,
                        expected_hash,
                        actual_hash,
                        current_mtime,
                    )?;
                    files_done += 1;
                    committed_android_sources
                        .push(specs_for_writer[current_index].android_path.clone());
                }
            }
        }

        // Producer dropped channel without EndFile (cancelled or errored): clean up .part file
        drop(current_file.take());
        if let Some(part) = current_part.take() {
            let _ = std::fs::remove_file(part);
        }

        Ok(committed_android_sources)
    });

    // Producer loop reading frames from USB bulk socket
    let producer_res: Result<()> = async {
        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(anyhow!("Transfer cancelled"));
            }

            let frame = read_frame(&mut bulk).await?;
            if frame.flags & FLAG_END_OF_STREAM != 0 {
                break;
            }
            if frame.flags & FLAG_ERROR != 0 {
                let err = String::from_utf8_lossy(&frame.payload);
                return Err(anyhow!("Android BATCH_PULL error: {err}"));
            }

            // Single-frame item (<= 4 MB): [u32 index][u64 byteLen][i64 mtimeMs][bytes...][u64 xxhash64]
            // Chunked item (> 4 MB): 20-byte header frame, 1 MB data frames, 8-byte xxhash64 trailer frame
            if frame.payload.len() >= 28 {
                let idx = u32::from_be_bytes(frame.payload[0..4].try_into().unwrap()) as usize;
                let spec = filtered_specs
                    .get(idx)
                    .ok_or_else(|| anyhow!("Invalid BATCH_PULL item index: {idx}"))?;
                let byte_len = u64::from_be_bytes(frame.payload[4..12].try_into().unwrap());
                let mtime_ms = i64::from_be_bytes(frame.payload[12..20].try_into().unwrap());
                let body_end = frame.payload.len() - 8;
                let body_len = (body_end - 20) as u64;
                if body_len != byte_len {
                    return Err(anyhow!(
                        "Frame length mismatch for {}: header={byte_len}, payload={body_len}",
                        spec.android_path
                    ));
                }
                let expected_hash =
                    u64::from_be_bytes(frame.payload[body_end..].try_into().unwrap());

                let dest = spec.mac_dest_path.clone();
                let part = part_path_for(&dest);
                tx.send(RingMsg::StartFile {
                    index: idx,
                    dest_path: dest,
                    part_path: part,
                    total_len: byte_len,
                    mtime_ms,
                })
                .await?;

                if body_end > 20 {
                    tx.send(RingMsg::Chunk(frame.payload[20..body_end].to_vec()))
                        .await?;
                }
                tx.send(RingMsg::EndFile { expected_hash }).await?;
            } else if frame.payload.len() == 20 {
                let idx = u32::from_be_bytes(frame.payload[0..4].try_into().unwrap()) as usize;
                let spec = filtered_specs
                    .get(idx)
                    .ok_or_else(|| anyhow!("Invalid BATCH_PULL item index: {idx}"))?;
                let byte_len = u64::from_be_bytes(frame.payload[4..12].try_into().unwrap());
                let mtime_ms = i64::from_be_bytes(frame.payload[12..20].try_into().unwrap());
                let dest = spec.mac_dest_path.clone();
                let part = part_path_for(&dest);
                tx.send(RingMsg::StartFile {
                    index: idx,
                    dest_path: dest,
                    part_path: part,
                    total_len: byte_len,
                    mtime_ms,
                })
                .await?;

                let mut rem = byte_len;
                while rem > 0 {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err(anyhow!("Transfer cancelled"));
                    }
                    let chunk_frame = read_frame(&mut bulk).await?;
                    if chunk_frame.flags & FLAG_ERROR != 0 {
                        let err = String::from_utf8_lossy(&chunk_frame.payload);
                        return Err(anyhow!("Android BATCH_PULL chunk error: {err}"));
                    }
                    if chunk_frame.payload.is_empty() {
                        return Err(anyhow!("Unexpected empty chunk frame during BATCH_PULL"));
                    }
                    if chunk_frame.payload.len() as u64 > rem {
                        return Err(anyhow!("Chunk frame exceeded declared file length"));
                    }
                    rem -= chunk_frame.payload.len() as u64;
                    tx.send(RingMsg::Chunk(chunk_frame.payload)).await?;
                }
                let hash_frame = read_frame(&mut bulk).await?;
                if hash_frame.flags & FLAG_ERROR != 0 {
                    let err = String::from_utf8_lossy(&hash_frame.payload);
                    return Err(anyhow!("Android BATCH_PULL trailer error: {err}"));
                }
                if hash_frame.payload.len() != 8 {
                    return Err(anyhow!(
                        "Invalid xxHash64 trailer length: {}",
                        hash_frame.payload.len()
                    ));
                }
                let expected_hash = u64::from_be_bytes(hash_frame.payload[0..8].try_into()?);
                tx.send(RingMsg::EndFile { expected_hash }).await?;
            } else {
                return Err(anyhow!(
                    "Unexpected BATCH_PULL frame size: {} bytes",
                    frame.payload.len()
                ));
            }
        }
        Ok(())
    }
    .await;

    drop(tx);
    let writer_res = writer_handle.await?;

    if let Err(err) = producer_res {
        let is_cancel = cancel_flag.load(Ordering::Relaxed);
        let msg = err.to_string();
        on_progress(TransferProgress {
            id: transfer_id,
            direction: "pull".to_string(),
            current_file: if is_cancel { "Cancelled" } else { "Failed" }.to_string(),
            files_done: 0,
            files_total: total_files,
            bytes_done: 0,
            bytes_total: total_bytes,
            mb_per_sec: 0.0,
            status: if is_cancel { "cancelled" } else { "error" }.to_string(),
            error: Some(msg),
        });
        return Err(err);
    }

    let committed_sources = writer_res?;

    // Crash-safe Cut: only delete Android sources after verified commit on macOS,
    // and report an error if deletion fails instead of silently ignoring it.
    if delete_source_after_commit && !committed_sources.is_empty() {
        let del = client
            .file_ops("DELETE", committed_sources.clone(), None, None)
            .await?;
        if !del.ok {
            return Err(anyhow!(
                "Files were copied safely, but removing originals on Android failed: {}",
                del.error.unwrap_or_else(|| "unknown error".to_string())
            ));
        }
    }

    let elapsed = start_time.elapsed().as_secs_f64().max(0.001);
    on_progress(TransferProgress {
        id: transfer_id,
        direction: "pull".to_string(),
        current_file: "Completed".to_string(),
        files_done: committed_sources.len(),
        files_total: total_files,
        bytes_done: total_bytes,
        bytes_total: total_bytes,
        mb_per_sec: (total_bytes as f64 / (1024.0 * 1024.0)) / elapsed,
        status: "completed".to_string(),
        error: None,
    });

    Ok(committed_sources.len())
}

pub async fn execute_batch_push<F>(
    client: Arc<UsbBinaryClient>,
    transfer_id: String,
    sources_and_dests: Vec<(PathBuf, String)>,
    conflict_policy: ConflictPolicy,
    delete_source_after_commit: bool,
    cancel_flag: Arc<AtomicBool>,
    on_progress: F,
) -> Result<usize>
where
    F: Fn(TransferProgress) + Send + Sync + 'static,
{
    let mut specs = Vec::new();
    for (src_path, dest_dir) in sources_and_dests {
        collect_push_specs(&src_path, &dest_dir, &mut specs)?;
    }

    if specs.is_empty() {
        return Ok(0);
    }

    if conflict_policy == ConflictPolicy::Ask {
        let file_targets: Vec<String> = specs
            .iter()
            .filter(|s| !s.is_dir)
            .map(|s| s.android_dest_path.clone())
            .collect();
        if !file_targets.is_empty() {
            if let Ok(exists_res) = client.file_ops("EXISTS", file_targets, None, None).await {
                if let Some(first_hit) = exists_res.entries.first() {
                    let name = Path::new(first_hit)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    return Err(anyhow!("CONFLICT:{name}"));
                }
            }
        }
    }

    let policy_str = match conflict_policy {
        ConflictPolicy::Skip => "skip",
        ConflictPolicy::KeepBoth => "keepBoth",
        ConflictPolicy::Replace | ConflictPolicy::Ask => "replace",
    };

    let total_files = specs.iter().filter(|s| !s.is_dir).count().max(specs.len());
    let total_bytes: u64 = specs.iter().map(|s| s.size).sum();

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct PushReqItem<'a> {
        dest_path: &'a str,
        size: u64,
        mtime_ms: i64,
        is_dir: bool,
        conflict_policy: &'a str,
    }
    #[derive(Serialize)]
    struct PushManifest<'a> {
        items: Vec<PushReqItem<'a>>,
    }

    let manifest = PushManifest {
        items: specs
            .iter()
            .map(|s| PushReqItem {
                dest_path: s.android_dest_path.as_str(),
                size: s.size,
                mtime_ms: s.mtime_ms,
                is_dir: s.is_dir,
                conflict_policy: policy_str,
            })
            .collect(),
    };
    let manifest_bytes = rmp_serde::to_vec_named(&manifest)?;

    let mut bulk = client.open_bulk_channel().await?;
    write_frame(&mut bulk, OP_BATCH_PUSH, 0, &manifest_bytes).await?;

    let start_time = Instant::now();
    let mut last_emit = Instant::now() - PROGRESS_THROTTLE;
    let mut bytes_done = 0u64;
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut completed_mac_sources = Vec::new();
    let mut files_done = 0usize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PushAck {
        status: u8,
        error: Option<String>,
    }

    for spec in &specs {
        if cancel_flag.load(Ordering::Relaxed) {
            on_progress(TransferProgress {
                id: transfer_id,
                direction: "push".to_string(),
                current_file: "Cancelled".to_string(),
                files_done,
                files_total: total_files,
                bytes_done,
                bytes_total: total_bytes,
                mb_per_sec: 0.0,
                status: "cancelled".to_string(),
                error: Some("Transfer cancelled".to_string()),
            });
            return Err(anyhow!("Transfer cancelled"));
        }

        if !spec.is_dir {
            let mut f = File::open(&spec.mac_source_path)?;
            let mut hasher = Xxh64::new(0);
            let fname = spec
                .mac_source_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    on_progress(TransferProgress {
                        id: transfer_id,
                        direction: "push".to_string(),
                        current_file: "Cancelled".to_string(),
                        files_done,
                        files_total: total_files,
                        bytes_done,
                        bytes_total: total_bytes,
                        mb_per_sec: 0.0,
                        status: "cancelled".to_string(),
                        error: Some("Transfer cancelled".to_string()),
                    });
                    return Err(anyhow!("Transfer cancelled"));
                }
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                write_frame(&mut bulk, OP_BATCH_PUSH, 0, &buf[..n]).await?;
                bytes_done += n as u64;

                if last_emit.elapsed() >= PROGRESS_THROTTLE {
                    last_emit = Instant::now();
                    let elapsed = start_time.elapsed().as_secs_f64().max(0.001);
                    on_progress(TransferProgress {
                        id: transfer_id.clone(),
                        direction: "push".to_string(),
                        current_file: fname.clone(),
                        files_done,
                        files_total: total_files,
                        bytes_done,
                        bytes_total: total_bytes,
                        mb_per_sec: (bytes_done as f64 / (1024.0 * 1024.0)) / elapsed,
                        status: "running".to_string(),
                        error: None,
                    });
                }
            }

            let digest = hasher.digest().to_be_bytes();
            write_frame(&mut bulk, OP_BATCH_PUSH, 0, &digest).await?;
        }

        let ack_frame = read_frame(&mut bulk).await?;
        let ack: PushAck = rmp_serde::from_slice(&ack_frame.payload)?;
        if ack.status != 0 {
            let err_msg = format!(
                "Android rejected {}: {}",
                spec.android_dest_path,
                ack.error.unwrap_or_else(|| "unknown error".to_string())
            );
            on_progress(TransferProgress {
                id: transfer_id,
                direction: "push".to_string(),
                current_file: "Failed".to_string(),
                files_done,
                files_total: total_files,
                bytes_done,
                bytes_total: total_bytes,
                mb_per_sec: 0.0,
                status: "error".to_string(),
                error: Some(err_msg.clone()),
            });
            return Err(anyhow!(err_msg));
        }

        if !spec.is_dir {
            files_done += 1;
            completed_mac_sources.push(spec.mac_source_path.clone());
        }
    }

    let _ = read_frame(&mut bulk).await;

    if delete_source_after_commit {
        for path in &completed_mac_sources {
            let _ = trash::delete(path);
        }
    }

    let elapsed = start_time.elapsed().as_secs_f64().max(0.001);
    on_progress(TransferProgress {
        id: transfer_id,
        direction: "push".to_string(),
        current_file: "Completed".to_string(),
        files_done,
        files_total: total_files,
        bytes_done,
        bytes_total: total_bytes,
        mb_per_sec: (bytes_done as f64 / (1024.0 * 1024.0)) / elapsed,
        status: "completed".to_string(),
        error: None,
    });

    Ok(completed_mac_sources.len())
}

pub fn collect_push_specs(
    src: &Path,
    android_dest_dir: &str,
    out: &mut Vec<PushSpec>,
) -> Result<()> {
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if is_macos_junk(name) {
        return Ok(());
    }
    let android_target = format!("{}/{}", android_dest_dir.trim_end_matches('/'), name);
    if src.is_dir() {
        let mut has_children = false;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let child_name = entry.file_name().to_string_lossy().to_string();
            if is_macos_junk(&child_name) {
                continue;
            }
            has_children = true;
            collect_push_specs(&entry.path(), &android_target, out)?;
        }
        // Preserve empty directories on Android
        if !has_children {
            out.push(PushSpec {
                mac_source_path: src.to_path_buf(),
                android_dest_path: android_target,
                size: 0,
                mtime_ms: 0,
                is_dir: true,
            });
        }
    } else if src.is_file() {
        let meta = std::fs::metadata(src)?;
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push(PushSpec {
            mac_source_path: src.to_path_buf(),
            android_dest_path: android_target,
            size: meta.len(),
            mtime_ms,
            is_dir: false,
        });
    }
    Ok(())
}
