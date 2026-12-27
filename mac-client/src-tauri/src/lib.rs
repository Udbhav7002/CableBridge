pub mod cache;
pub mod clipboard;
pub mod local_fs;
pub mod transfer;
pub mod usb;

use crate::cache::thumb_cache::ThumbCache;
use crate::clipboard::pasteboard::{
    get_pasteboard_change_count, read_finder_file_urls, write_file_urls_to_pasteboard,
};
use crate::clipboard::state::{
    ClipboardItem, ClipboardManager, ClipboardMode, PaneOrigin, UndoAction,
};
use crate::local_fs::{
    copy_local_items, default_mac_home, list_local_dir, move_local_items, LocalEntry,
};
use crate::transfer::pipeline::{execute_batch_pull, execute_batch_push, PullSpec};
use crate::transfer::verify::{
    is_macos_junk, mime_type_for_path, parse_http_range, ConflictPolicy,
};
use crate::usb::client::{AndroidEntry, DeviceInfo, FileOpResult, UsbBinaryClient};
use crate::usb::link::{
    check_adb_status as detect_adb_status, resolve_bundled_apk, AdbLink, AdbStatus,
    ConnectedDevice, UsbLink,
};
use crate::usb::watcher::run_hotplug_watcher;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::http::{header, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

const APP_ID: &str = "com.cablebridge.desktop";

pub struct AppState {
    pub adb_link: Arc<AdbLink>,
    pub link: Arc<dyn UsbLink>,
    pub active_client: RwLock<Option<Arc<UsbBinaryClient>>>,
    pub devices: RwLock<Vec<ConnectedDevice>>,
    pub adb_status: RwLock<AdbStatus>,
    pub agent_status: RwLock<String>,
    pub thumb_cache: Arc<ThumbCache>,
    pub clipboard: Mutex<ClipboardManager>,
    pub active_transfers: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let adb_link = Arc::new(AdbLink::new());
        let link: Arc<dyn UsbLink> = adb_link.clone();
        Self {
            adb_link,
            link,
            active_client: RwLock::new(None),
            devices: RwLock::new(Vec::new()),
            adb_status: RwLock::new(detect_adb_status()),
            agent_status: RwLock::new("disconnected".to_string()),
            thumb_cache: Arc::new(ThumbCache::new(APP_ID)),
            clipboard: Mutex::new(ClipboardManager::default()),
            active_transfers: Mutex::new(HashMap::new()),
        }
    }

    async fn client(&self) -> Result<Arc<UsbBinaryClient>, String> {
        self.active_client
            .read()
            .await
            .clone()
            .ok_or_else(|| "No authorized Android device connected".to_string())
    }

    async fn register_transfer(&self, id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.active_transfers
            .lock()
            .await
            .insert(id.to_string(), flag.clone());
        flag
    }

    async fn unregister_transfer(&self, id: &str) {
        self.active_transfers.lock().await.remove(id);
    }
}

fn clipboard_stage_root() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(APP_ID)
        .join("clipboard-stage")
}

fn cleanup_clipboard_stage_dir(keep_dir: Option<&Path>) {
    let root = clipboard_stage_root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(keep) = keep_dir {
            if path == keep {
                continue;
            }
        }
        let _ = std::fs::remove_dir_all(path);
    }
}

fn enrich_mac_items(sources: Vec<ClipboardItem>) -> Vec<ClipboardItem> {
    sources
        .into_iter()
        .map(|mut item| {
            if let Ok(meta) = std::fs::metadata(&item.path) {
                item.is_dir = meta.is_dir();
                item.size = if meta.is_dir() { 0 } else { meta.len() };
            }
            item
        })
        .collect()
}

#[tauri::command]
async fn get_adb_status(state: State<'_, AppState>) -> Result<AdbStatus, String> {
    let status = detect_adb_status();
    *state.adb_status.write().await = status.clone();
    Ok(status)
}

#[tauri::command]
async fn get_agent_status(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.agent_status.read().await.clone())
}

#[tauri::command]
async fn install_android_agent(
    serial: String,
    apk_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let apk = apk_path
        .map(PathBuf::from)
        .or_else(resolve_bundled_apk)
        .ok_or_else(|| {
            "No bundled Android APK found. Place cablebridge-agent.apk in Contents/Resources/android/."
                .to_string()
        })?;
    state
        .adb_link
        .install_apk(&serial, &apk)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn launch_android_agent(serial: String, state: State<'_, AppState>) -> Result<(), String> {
    state
        .adb_link
        .launch_agent(&serial)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel_transfer(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    let guard = state.active_transfers.lock().await;
    if let Some(flag) = guard.get(&id) {
        flag.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
async fn get_connected_devices(state: State<'_, AppState>) -> Result<Vec<ConnectedDevice>, String> {
    Ok(state.devices.read().await.clone())
}

#[tauri::command]
async fn select_device(serial: String, state: State<'_, AppState>) -> Result<(), String> {
    let client = Arc::new(UsbBinaryClient::new(Arc::clone(&state.link), serial));
    *state.active_client.write().await = Some(client);
    Ok(())
}

#[tauri::command]
async fn get_device_info(state: State<'_, AppState>) -> Result<DeviceInfo, String> {
    let client = state.client().await?;
    client.get_info().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_android_dir(
    path: String,
    sort_by: String,
    sort_desc: bool,
    show_hidden: bool,
    state: State<'_, AppState>,
) -> Result<Vec<AndroidEntry>, String> {
    let client = state.client().await?;
    client
        .list_dir(&path, &sort_by, sort_desc, show_hidden)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_android_virtual(
    category: String,
    show_hidden: bool,
    state: State<'_, AppState>,
) -> Result<Vec<AndroidEntry>, String> {
    let client = state.client().await?;
    client
        .list_virtual(&category, show_hidden)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn android_file_ops(
    action: String,
    sources: Vec<String>,
    dest: Option<String>,
    new_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<FileOpResult, String> {
    let client = state.client().await?;
    let res = client
        .file_ops(&action, sources.clone(), dest.clone(), new_name.clone())
        .await
        .map_err(|e| e.to_string())?;

    if res.ok && action.eq_ignore_ascii_case("RENAME") {
        if let (Some(old_path), Some(nn)) = (sources.first(), new_name) {
            let p = Path::new(old_path);
            let old_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let new_path = p
                .parent()
                .map(|par| format!("{}/{}", par.to_string_lossy(), nn))
                .unwrap_or_else(|| nn.clone());
            state.clipboard.lock().await.push_undo(UndoAction::Rename {
                origin: PaneOrigin::Android,
                old_path: old_path.clone(),
                new_path,
                old_name,
            });
        }
    } else if res.ok && action.eq_ignore_ascii_case("MOVE") {
        let moved_pairs: Vec<(String, String)> = res
            .entries
            .iter()
            .filter_map(|e| {
                let mut parts = e.splitn(2, "=>");
                Some((parts.next()?.to_string(), parts.next()?.to_string()))
            })
            .collect();
        if !moved_pairs.is_empty() {
            state.clipboard.lock().await.push_undo(UndoAction::Move {
                origin: PaneOrigin::Android,
                moved_pairs,
            });
        }
    }
    Ok(res)
}

#[tauri::command]
async fn get_mac_home() -> Result<String, String> {
    Ok(default_mac_home())
}

#[tauri::command]
async fn list_mac_dir(
    path: String,
    sort_by: String,
    sort_desc: bool,
    show_hidden: bool,
) -> Result<Vec<LocalEntry>, String> {
    list_local_dir(&path, &sort_by, sort_desc, show_hidden).map_err(|e| e.to_string())
}

#[tauri::command]
async fn mac_file_ops(
    action: String,
    sources: Vec<String>,
    dest: Option<String>,
    new_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    match action.to_uppercase().as_str() {
        "MKDIR" => {
            let target = dest
                .or_else(|| sources.first().cloned())
                .ok_or("Missing directory path")?;
            std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
        }
        "RENAME" => {
            let src = sources.first().ok_or("Missing source")?;
            let nn = new_name.ok_or("Missing new name")?;
            if nn.trim().is_empty() || nn == "." || nn == ".." || nn.contains('/') || nn.contains('\\') {
                return Err("Invalid filename".to_string());
            }
            let p = Path::new(src);
            let old_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let target = p.parent().ok_or("No parent directory")?.join(&nn);
            if target.exists() {
                return Err("Target already exists".to_string());
            }
            std::fs::rename(p, &target).map_err(|e| e.to_string())?;
            state.clipboard.lock().await.push_undo(UndoAction::Rename {
                origin: PaneOrigin::Mac,
                old_path: src.clone(),
                new_path: target.to_string_lossy().to_string(),
                old_name,
            });
        }
        "DELETE" => {
            for s in sources {
                trash::delete(Path::new(&s)).map_err(|e| e.to_string())?;
            }
        }
        _ => return Err(format!("Unsupported Mac file op: {action}")),
    }
    Ok(())
}

#[tauri::command]
async fn clipboard_set(
    mode: ClipboardMode,
    origin: PaneOrigin,
    items: Vec<ClipboardItem>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let change_count = if origin == PaneOrigin::Mac && mode == ClipboardMode::Copy {
        let paths: Vec<PathBuf> = items.iter().map(|i| PathBuf::from(&i.path)).collect();
        write_file_urls_to_pasteboard(&paths)
    } else {
        get_pasteboard_change_count()
    };

    state
        .clipboard
        .lock()
        .await
        .set_clipboard(mode, origin, items.clone(), change_count);

    // Stage Android Copy items locally so Cmd+V in Finder/Desktop works;
    // remove previous staging directories first so disk usage stays bounded.
    if origin == PaneOrigin::Android && mode == ClipboardMode::Copy && !items.is_empty() {
        let total_size: u64 = items.iter().map(|i| i.size).sum();
        let all_files = items.iter().all(|i| !i.is_dir);
        if all_files && total_size <= 512 * 1024 * 1024 {
            if let Some(client) = state.active_client.read().await.clone() {
                let app_clone = app.clone();
                tauri::async_runtime::spawn(async move {
                    let stage_dir = clipboard_stage_root().join(Uuid::new_v4().to_string());
                    cleanup_clipboard_stage_dir(Some(&stage_dir));
                    let _ = std::fs::create_dir_all(&stage_dir);
                    let specs: Vec<PullSpec> = items
                        .iter()
                        .map(|i| PullSpec {
                            android_path: i.path.clone(),
                            mac_dest_path: stage_dir.join(&i.name),
                            expected_size: i.size,
                        })
                        .collect();
                    let staged_paths: Vec<PathBuf> =
                        specs.iter().map(|s| s.mac_dest_path.clone()).collect();
                    let tid = Uuid::new_v4().to_string();
                    let cancel = Arc::new(AtomicBool::new(false));
                    if execute_batch_pull(
                        client,
                        tid,
                        specs,
                        ConflictPolicy::Replace,
                        false,
                        cancel,
                        |_| {},
                    )
                    .await
                    .is_ok()
                    {
                        let pb_count = write_file_urls_to_pasteboard(&staged_paths);
                        let st = app_clone.state::<AppState>();
                        let mut guard = st.clipboard.lock().await;
                        guard.state.last_pasteboard_change_count = pb_count;
                    } else {
                        let _ = std::fs::remove_dir_all(&stage_dir);
                    }
                });
            }
        }
    }

    Ok(())
}

#[tauri::command]
async fn transfer_drop_paths(
    src_origin: PaneOrigin,
    dest_origin: PaneOrigin,
    sources: Vec<ClipboardItem>,
    dest_dir: String,
    conflict_policy: Option<ConflictPolicy>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    if sources.is_empty() {
        return Ok(0);
    }
    let sources = if src_origin == PaneOrigin::Mac {
        enrich_mac_items(sources)
    } else {
        sources
    };

    ClipboardManager::validate_self_containment(&sources, &dest_dir)?;
    let source_paths: Vec<String> = sources.iter().map(|i| i.path.clone()).collect();
    let policy = conflict_policy.unwrap_or(ConflictPolicy::KeepBoth);

    match (src_origin, dest_origin) {
        (PaneOrigin::Android, PaneOrigin::Mac) => {
            let client = state.client().await?;
            let specs: Vec<PullSpec> = sources
                .iter()
                .map(|i| PullSpec {
                    android_path: i.path.clone(),
                    mac_dest_path: Path::new(&dest_dir).join(&i.name),
                    expected_size: i.size,
                })
                .collect();
            let tid = Uuid::new_v4().to_string();
            let cancel = state.register_transfer(&tid).await;
            let app_clone = app.clone();
            let res = execute_batch_pull(client, tid.clone(), specs, policy, false, cancel, move |prog| {
                let _ = app_clone.emit("transfer-progress", prog);
            })
            .await
            .map_err(|e| e.to_string());
            state.unregister_transfer(&tid).await;
            res
        }
        (PaneOrigin::Mac, PaneOrigin::Android) => {
            let client = state.client().await?;
            let pairs: Vec<(PathBuf, String)> = source_paths
                .into_iter()
                .map(|p| (PathBuf::from(p), dest_dir.clone()))
                .collect();
            let tid = Uuid::new_v4().to_string();
            let cancel = state.register_transfer(&tid).await;
            let app_clone = app.clone();
            let res = execute_batch_push(client, tid.clone(), pairs, policy, false, cancel, move |prog| {
                let _ = app_clone.emit("transfer-progress", prog);
            })
            .await
            .map_err(|e| e.to_string());
            state.unregister_transfer(&tid).await;
            res
        }
        (PaneOrigin::Android, PaneOrigin::Android) => {
            let client = state.client().await?;
            let res = client
                .file_ops("COPY", source_paths, Some(dest_dir), None)
                .await
                .map_err(|e| e.to_string())?;
            if !res.ok {
                return Err(res.error.unwrap_or_else(|| "Android copy failed".to_string()));
            }
            Ok(res.affected as usize)
        }
        (PaneOrigin::Mac, PaneOrigin::Mac) => {
            copy_local_items(&source_paths, &dest_dir).map_err(|e| e.to_string())
        }
    }
}

#[tauri::command]
async fn clipboard_clear(state: State<'_, AppState>) -> Result<(), String> {
    state.clipboard.lock().await.clear();
    Ok(())
}

#[tauri::command]
async fn clipboard_get_state(
    state: State<'_, AppState>,
) -> Result<crate::clipboard::state::AppClipboard, String> {
    Ok(state.clipboard.lock().await.state.clone())
}

#[tauri::command]
async fn clipboard_paste(
    dest_origin: PaneOrigin,
    dest_dir: String,
    conflict_policy: ConflictPolicy,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let current_pb_count = get_pasteboard_change_count();
    let clip_snapshot = { state.clipboard.lock().await.state.clone() };

    // Finder -> App detection
    if current_pb_count != clip_snapshot.last_pasteboard_change_count {
        let finder_paths = read_finder_file_urls();
        if !finder_paths.is_empty() && dest_origin == PaneOrigin::Android {
            let client = state.client().await?;
            let pairs: Vec<(PathBuf, String)> = finder_paths
                .into_iter()
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| !is_macos_junk(n))
                        .unwrap_or(true)
                })
                .map(|p| (p, dest_dir.clone()))
                .collect();
            let tid = Uuid::new_v4().to_string();
            let cancel = state.register_transfer(&tid).await;
            let app_clone = app.clone();
            let res = execute_batch_push(
                client,
                tid.clone(),
                pairs,
                conflict_policy,
                false,
                cancel,
                move |prog| {
                    let _ = app_clone.emit("transfer-progress", prog);
                },
            )
            .await
            .map_err(|e| e.to_string());
            state.unregister_transfer(&tid).await;
            return res;
        }
    }

    let mode = clip_snapshot
        .mode
        .ok_or_else(|| "Clipboard is empty".to_string())?;
    let src_origin = clip_snapshot
        .origin
        .ok_or_else(|| "Clipboard origin missing".to_string())?;

    if clip_snapshot.items.is_empty() {
        return Ok(0);
    }

    ClipboardManager::validate_self_containment(&clip_snapshot.items, &dest_dir)?;

    let is_cut = mode == ClipboardMode::Cut;
    let source_paths: Vec<String> = clip_snapshot.items.iter().map(|i| i.path.clone()).collect();

    let count = match (src_origin, dest_origin) {
        (PaneOrigin::Android, PaneOrigin::Android) => {
            let client = state.client().await?;
            let same_dir = clip_snapshot.items.iter().all(|i| {
                Path::new(&i.path)
                    .parent()
                    .map(|p| p.to_string_lossy() == dest_dir.trim_end_matches('/'))
                    .unwrap_or(false)
            });
            if is_cut && same_dir {
                state.clipboard.lock().await.clear();
                return Ok(0);
            }
            let action = if is_cut { "MOVE" } else { "COPY" };
            let res = client
                .file_ops(action, source_paths, Some(dest_dir), None)
                .await
                .map_err(|e| e.to_string())?;
            if !res.ok {
                return Err(res.error.unwrap_or_else(|| "Android file op failed".to_string()));
            }
            if is_cut {
                let moved_pairs: Vec<(String, String)> = res
                    .entries
                    .iter()
                    .filter_map(|e| {
                        let mut parts = e.splitn(2, "=>");
                        Some((parts.next()?.to_string(), parts.next()?.to_string()))
                    })
                    .collect();
                if !moved_pairs.is_empty() {
                    state.clipboard.lock().await.push_undo(UndoAction::Move {
                        origin: PaneOrigin::Android,
                        moved_pairs,
                    });
                }
            }
            res.affected as usize
        }
        (PaneOrigin::Android, PaneOrigin::Mac) => {
            let client = state.client().await?;
            let specs: Vec<PullSpec> = clip_snapshot
                .items
                .iter()
                .map(|i| PullSpec {
                    android_path: i.path.clone(),
                    mac_dest_path: Path::new(&dest_dir).join(&i.name),
                    expected_size: i.size,
                })
                .collect();
            let tid = Uuid::new_v4().to_string();
            let cancel = state.register_transfer(&tid).await;
            let app_clone = app.clone();
            let res = execute_batch_pull(
                client,
                tid.clone(),
                specs,
                conflict_policy,
                is_cut,
                cancel,
                move |prog| {
                    let _ = app_clone.emit("transfer-progress", prog);
                },
            )
            .await
            .map_err(|e| e.to_string());
            state.unregister_transfer(&tid).await;
            res?
        }
        (PaneOrigin::Mac, PaneOrigin::Android) => {
            let client = state.client().await?;
            let pairs: Vec<(PathBuf, String)> = source_paths
                .into_iter()
                .map(|p| (PathBuf::from(p), dest_dir.clone()))
                .collect();
            let tid = Uuid::new_v4().to_string();
            let cancel = state.register_transfer(&tid).await;
            let app_clone = app.clone();
            let res = execute_batch_push(
                client,
                tid.clone(),
                pairs,
                conflict_policy,
                is_cut,
                cancel,
                move |prog| {
                    let _ = app_clone.emit("transfer-progress", prog);
                },
            )
            .await
            .map_err(|e| e.to_string());
            state.unregister_transfer(&tid).await;
            res?
        }
        (PaneOrigin::Mac, PaneOrigin::Mac) => {
            if is_cut {
                let moved = move_local_items(&source_paths, &dest_dir).map_err(|e| e.to_string())?;
                let count = moved.len();
                if !moved.is_empty() {
                    state.clipboard.lock().await.push_undo(UndoAction::Move {
                        origin: PaneOrigin::Mac,
                        moved_pairs: moved,
                    });
                }
                count
            } else {
                copy_local_items(&source_paths, &dest_dir).map_err(|e| e.to_string())?
            }
        }
    };

    if is_cut {
        state.clipboard.lock().await.clear();
    }
    Ok(count)
}

#[tauri::command]
async fn clipboard_undo(state: State<'_, AppState>) -> Result<bool, String> {
    let action = state.clipboard.lock().await.pop_undo();
    let Some(action) = action else {
        return Ok(false);
    };

    match action {
        UndoAction::Rename {
            origin,
            new_path,
            old_name,
            ..
        } => match origin {
            PaneOrigin::Android => {
                let client = state.client().await?;
                let res = client
                    .file_ops("RENAME", vec![new_path], None, Some(old_name))
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(res.ok)
            }
            PaneOrigin::Mac => {
                let cur = Path::new(&new_path);
                if let Some(parent) = cur.parent() {
                    std::fs::rename(cur, parent.join(old_name)).map_err(|e| e.to_string())?;
                }
                Ok(true)
            }
        },
        UndoAction::Move {
            origin,
            moved_pairs,
        } => match origin {
            PaneOrigin::Mac => {
                for (orig, current) in moved_pairs {
                    std::fs::rename(current, orig).map_err(|e| e.to_string())?;
                }
                Ok(true)
            }
            PaneOrigin::Android => {
                let client = state.client().await?;
                let mut ok_all = true;
                for (orig, current) in moved_pairs {
                    let Some(parent) = Path::new(&orig).parent() else {
                        continue;
                    };
                    let dest_dir = parent.to_string_lossy().to_string();
                    let res = client
                        .file_ops("MOVE", vec![current], Some(dest_dir), None)
                        .await
                        .map_err(|e| e.to_string())?;
                    if !res.ok {
                        ok_all = false;
                    }
                }
                Ok(ok_all)
            }
        },
    }
}

fn parse_query_params(url_str: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(parsed) = url::Url::parse(url_str) {
        for (k, v) in parsed.query_pairs() {
            map.insert(k.to_string(), v.to_string());
        }
    }
    map
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    cleanup_clipboard_stage_dir(None);
    let app_state = AppState::new();

    tauri::Builder::default()
        .manage(app_state)
        .register_asynchronous_uri_scheme_protocol("phone-thumb", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                let uri = req.uri().to_string();
                let params = parse_query_params(&uri);
                let parsed = match url::Url::parse(&uri) {
                    Ok(u) => u,
                    Err(_) => {
                        responder.respond(
                            Response::builder()
                                .status(StatusCode::BAD_REQUEST)
                                .body(Vec::new())
                                .unwrap(),
                        );
                        return;
                    }
                };

                let thumb_key = parsed.path().trim_start_matches('/').to_string();
                let file_path = params.get("path").cloned().unwrap_or_default();
                let max_dim: u32 = params
                    .get("dim")
                    .and_then(|d| d.parse().ok())
                    .unwrap_or(320);
                let cache_key = format!("{thumb_key}_{max_dim}");

                let state = app.state::<AppState>();
                if let Some(cached) = state.thumb_cache.get(&cache_key) {
                    responder.respond(
                        Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "image/webp")
                            .body(cached)
                            .unwrap(),
                    );
                    return;
                }

                let client_opt = state.active_client.read().await.clone();
                if let Some(client) = client_opt {
                    if let Ok(bytes) = client.get_thumb(&thumb_key, &file_path, max_dim).await {
                        state.thumb_cache.put(&cache_key, bytes.clone());
                        responder.respond(
                            Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, "image/webp")
                                .body(bytes)
                                .unwrap(),
                        );
                        return;
                    }
                }

                responder.respond(
                    Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Vec::new())
                        .unwrap(),
                );
            });
        })
        .register_asynchronous_uri_scheme_protocol("phone-stream", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                let uri = req.uri().to_string();
                let params = parse_query_params(&uri);
                let file_path = params.get("path").cloned().unwrap_or_default();
                let total_size: u64 = params
                    .get("size")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);

                let range_hdr = req
                    .headers()
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("bytes=0-");

                let max_chunk: u64 = 2 * 1024 * 1024; // 2 MB max slice
                let (start, chunk_len) = match parse_http_range(range_hdr, total_size, max_chunk) {
                    Ok(r) => r,
                    Err(_) => {
                        let content_range = if total_size > 0 {
                            format!("bytes */{total_size}")
                        } else {
                            "bytes */*".to_string()
                        };
                        responder.respond(
                            Response::builder()
                                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                                .header(header::CONTENT_RANGE, content_range)
                                .body(Vec::new())
                                .unwrap(),
                        );
                        return;
                    }
                };

                let mime = mime_type_for_path(&file_path);
                let state = app.state::<AppState>();
                let client_opt = state.active_client.read().await.clone();
                if let Some(client) = client_opt {
                    if let Ok(slice) = client.stream_range(&file_path, start, chunk_len).await {
                        let slice_len = slice.len();
                        let end = if slice_len == 0 {
                            start
                        } else {
                            start + (slice_len as u64 - 1)
                        };
                        let content_range = if total_size > 0 {
                            format!("bytes {start}-{end}/{total_size}")
                        } else {
                            format!("bytes {start}-{end}/*")
                        };
                        responder.respond(
                            Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header(header::CONTENT_TYPE, mime)
                                .header(header::ACCEPT_RANGES, "bytes")
                                .header(header::CONTENT_LENGTH, slice_len.to_string())
                                .header(header::CONTENT_RANGE, content_range)
                                .body(slice)
                                .unwrap(),
                        );
                        return;
                    }
                }

                responder.respond(
                    Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Vec::new())
                        .unwrap(),
                );
            });
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let handle_for_watcher = handle.clone();
            tauri::async_runtime::spawn(run_hotplug_watcher(move |devs, adb_status| {
                let h = handle_for_watcher.clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<AppState>();
                    *st.adb_status.write().await = adb_status.clone();
                    *st.devices.write().await = devs.clone();

                    let ready_dev = devs.iter().find(|d| d.state == "device");
                    if let Some(first) = ready_dev {
                        let need_set = {
                            let guard = st.active_client.read().await;
                            guard
                                .as_ref()
                                .map(|c| c.serial() != first.serial)
                                .unwrap_or(true)
                        };
                        if need_set {
                            let client = Arc::new(UsbBinaryClient::new(
                                Arc::clone(&st.link),
                                first.serial.clone(),
                            ));
                            *st.active_client.write().await = Some(client);
                        }
                    } else {
                        *st.active_client.write().await = None;
                        let new_agent_status = if !adb_status.available {
                            "adb_missing"
                        } else if devs.iter().any(|d| d.state == "unauthorized") {
                            "unauthorized"
                        } else {
                            "disconnected"
                        };
                        *st.agent_status.write().await = new_agent_status.to_string();
                        let _ = h.emit("usb-agent-status", new_agent_status);
                    }
                    let _ = h.emit("adb-status-changed", adb_status);
                    let _ = h.emit("usb-devices-changed", devs);
                });
            }));

            // 3-second heartbeat tracking agent liveness and emitting status changes
            let handle_for_hb = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut consecutive_failures = 0u32;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    let st = handle_for_hb.state::<AppState>();
                    let client_opt = st.active_client.read().await.clone();
                    if let Some(client) = client_opt {
                        match client.ping().await {
                            Ok(()) => {
                                consecutive_failures = 0;
                                let mut cur = st.agent_status.write().await;
                                if *cur != "connected" {
                                    *cur = "connected".to_string();
                                    drop(cur);
                                    let _ = handle_for_hb.emit("usb-agent-status", "connected");
                                }
                            }
                            Err(_) => {
                                consecutive_failures += 1;
                                let next_status = if consecutive_failures >= 2 {
                                    st.link.invalidate_forward(client.serial()).await;
                                    "agent_stopped"
                                } else {
                                    "reconnecting"
                                };
                                let mut cur = st.agent_status.write().await;
                                if *cur != next_status {
                                    *cur = next_status.to_string();
                                    drop(cur);
                                    let _ = handle_for_hb.emit("usb-agent-status", next_status);
                                }
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_adb_status,
            get_agent_status,
            install_android_agent,
            launch_android_agent,
            cancel_transfer,
            get_connected_devices,
            select_device,
            get_device_info,
            list_android_dir,
            list_android_virtual,
            android_file_ops,
            get_mac_home,
            list_mac_dir,
            mac_file_ops,
            clipboard_set,
            clipboard_clear,
            clipboard_get_state,
            clipboard_paste,
            clipboard_undo,
            transfer_drop_paths
        ])
        .run(tauri::generate_context!())
        .expect("error while running CableBridge Tauri application");
}
