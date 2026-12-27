use async_trait::async_trait;
use fast_usb_files_lib::cache::thumb_cache::ThumbCache;
use fast_usb_files_lib::clipboard::state::{ClipboardItem, ClipboardManager};
use fast_usb_files_lib::local_fs::copy_local_items;
use fast_usb_files_lib::transfer::pipeline::{
    collect_push_specs, execute_batch_pull, resolve_pull_specs, PullSpec,
};
use fast_usb_files_lib::transfer::verify::{
    commit_part_file, is_macos_junk, mime_type_for_path, parse_http_range, part_path_for,
    resolve_keep_both, xxh64_bytes, ConflictPolicy,
};
use fast_usb_files_lib::usb::client::{
    encode_header, read_frame, write_frame, UsbBinaryClient, FLAG_END_OF_STREAM, FLAG_RESPONSE,
    HEADER_SIZE, MAGIC, OP_BATCH_PULL, OP_LIST_DIR,
};
use fast_usb_files_lib::usb::link::{parse_forwarded_port, AsyncStream, UsbLink, UsbSpeedTier};
use fast_usb_files_lib::usb::watcher::parse_adb_devices_output;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tempfile::tempdir;
use tokio::sync::Mutex;

#[tokio::test]
async fn frame_roundtrip_matches_spec() {
    let mut buf = Vec::new();
    let payload = b"hello-usb";
    write_frame(&mut buf, OP_LIST_DIR, FLAG_RESPONSE, payload)
        .await
        .unwrap();

    assert_eq!(buf.len(), HEADER_SIZE + payload.len());
    assert_eq!(buf[0], MAGIC);
    assert_eq!(buf[1], OP_LIST_DIR);

    let mut cursor = std::io::Cursor::new(buf);
    let frame = read_frame(&mut cursor).await.unwrap();
    assert_eq!(frame.op_code, OP_LIST_DIR);
    assert_eq!(frame.flags, FLAG_RESPONSE);
    assert_eq!(frame.payload, payload);

    let hdr = encode_header(OP_LIST_DIR, FLAG_RESPONSE, payload.len() as u32);
    assert_eq!(hdr[0], 0xFA);
}

#[test]
fn xxh64_matches_reference_vectors() {
    assert_eq!(format!("{:016x}", xxh64_bytes(b"")), "ef46db3751d8e999");
    assert_eq!(format!("{:016x}", xxh64_bytes(b"abc")), "44bc2cf5ad770999");
}

#[test]
fn part_file_commit_and_mismatch_rollback() {
    let dir = tempdir().unwrap();
    let dest = dir.path().join("photo.dng");
    let part = part_path_for(&dest);

    {
        let mut f = std::fs::File::create(&part).unwrap();
        f.write_all(b"raw-image-bytes").unwrap();
    }

    let hash = xxh64_bytes(b"raw-image-bytes");
    commit_part_file(&part, &dest, 15, 15, hash, hash, 1_700_000_000_000).unwrap();
    assert!(dest.exists());
    assert!(!part.exists());

    let copy_path = resolve_keep_both(&dest);
    assert_eq!(copy_path.file_name().unwrap().to_str().unwrap(), "photo - Copy.dng");

    let part2 = part_path_for(&dest);
    std::fs::write(&part2, b"corrupt").unwrap();
    let err = commit_part_file(&part2, &dest, 7, 7, 0xdeadbeef, xxh64_bytes(b"corrupt"), 0);
    assert!(err.is_err());
    assert!(!part2.exists());
}

#[test]
fn macos_junk_and_self_containment_guards() {
    assert!(is_macos_junk(".DS_Store"));
    assert!(is_macos_junk("._IMG_001.JPG"));
    assert!(!is_macos_junk("IMG_001.JPG"));

    let items = vec![ClipboardItem {
        path: "/storage/emulated/0/DCIM".to_string(),
        name: "DCIM".to_string(),
        is_dir: true,
        size: 0,
    }];
    assert!(ClipboardManager::validate_self_containment(&items, "/storage/emulated/0/DCIM/Camera").is_err());
    assert!(ClipboardManager::validate_self_containment(&items, "/storage/emulated/0/Download").is_ok());

    let dir = tempdir().unwrap();
    let parent = dir.path().join("folder");
    let child = parent.join("sub");
    std::fs::create_dir_all(&child).unwrap();
    let err = copy_local_items(&[parent.to_string_lossy().to_string()], &child.to_string_lossy());
    assert!(err.is_err());
}

#[test]
fn adb_parser_surfaces_unauthorized_and_multi_device_speeds() {
    let sample = "\
List of devices attached
SER123\tdevice usb:1-1 product:cheetah model:Pixel_7_Pro device:cheetah
SER999\tunauthorized usb:1-2 model:Galaxy_S24
SER888\toffline usb:1-3
";
    let speeds = vec![(Some("SER123".to_string()), UsbSpeedTier::Usb3Gen2)];
    let devs = parse_adb_devices_output(sample, &speeds);
    assert_eq!(devs.len(), 3);

    assert_eq!(devs[0].state, "device");
    assert_eq!(devs[0].speed, UsbSpeedTier::Usb3Gen2);
    assert!(devs[0].hint.is_none());

    assert_eq!(devs[1].state, "unauthorized");
    assert_eq!(devs[1].speed, UsbSpeedTier::Unknown); // Must NOT borrow SER123's speed
    assert!(devs[1].hint.as_deref().unwrap().contains("Allow USB debugging"));

    assert_eq!(devs[2].state, "offline");
    assert!(devs[2].hint.is_some());
}

#[test]
fn ephemeral_port_parsing_works() {
    assert_eq!(parse_forwarded_port("59321\n"), Some(59321));
    assert_eq!(parse_forwarded_port("\n  61002 \n"), Some(61002));
    assert_eq!(parse_forwarded_port("0\n"), None);
    assert_eq!(parse_forwarded_port("error: failed\n"), None);
}

#[test]
fn http_range_and_mime_helpers() {
    assert_eq!(parse_http_range("bytes=0-", 10_000, 1024).unwrap(), (0, 1024));
    assert_eq!(parse_http_range("bytes=100-199", 10_000, 1024).unwrap(), (100, 100));
    assert_eq!(parse_http_range("bytes=-500", 10_000, 1024).unwrap(), (9500, 500));
    assert!(parse_http_range("bytes=10000-", 10_000, 1024).is_err());

    assert_eq!(mime_type_for_path("/sdcard/DCIM/vid.mov"), "video/quicktime");
    assert_eq!(mime_type_for_path("/sdcard/Movies/clip.mkv"), "video/x-matroska");
    assert_eq!(mime_type_for_path("/sdcard/Docs/file.pdf"), "application/pdf");
    assert_eq!(mime_type_for_path("/sdcard/Music/song.flac"), "audio/flac");
    assert_eq!(mime_type_for_path("/sdcard/blob.bin"), "application/octet-stream");
}

#[test]
fn conflict_policy_ask_never_overwrites() {
    let dir = tempdir().unwrap();
    let dest = dir.path().join("IMG_001.JPG");
    std::fs::write(&dest, b"existing").unwrap();

    let spec = vec![PullSpec {
        android_path: "/storage/emulated/0/DCIM/IMG_001.JPG".to_string(),
        mac_dest_path: dest.clone(),
        expected_size: 100,
    }];

    let err = resolve_pull_specs(spec.clone(), ConflictPolicy::Ask).unwrap_err();
    assert!(err.to_string().contains("CONFLICT:IMG_001.JPG"));

    let skipped = resolve_pull_specs(spec.clone(), ConflictPolicy::Skip).unwrap();
    assert!(skipped.is_empty());

    let kept = resolve_pull_specs(spec, ConflictPolicy::KeepBoth).unwrap();
    assert_eq!(kept.len(), 1);
    assert_ne!(kept[0].mac_dest_path, dest);
}

#[test]
fn collect_push_specs_preserves_empty_dirs_and_filters_junk() {
    let dir = tempdir().unwrap();
    let empty_sub = dir.path().join("EmptyAlbum");
    std::fs::create_dir_all(&empty_sub).unwrap();
    std::fs::write(empty_sub.join(".DS_Store"), b"junk").unwrap();
    let photo = dir.path().join("photo.jpg");
    std::fs::write(&photo, b"jpegdata").unwrap();

    let mut specs = Vec::new();
    collect_push_specs(dir.path(), "/storage/emulated/0/Pictures", &mut specs).unwrap();
    assert!(specs.iter().any(|s| s.is_dir && s.android_dest_path.ends_with("EmptyAlbum")));
    assert!(specs.iter().any(|s| !s.is_dir && s.android_dest_path.ends_with("photo.jpg")));
    assert!(!specs.iter().any(|s| s.android_dest_path.contains(".DS_Store")));
}

#[test]
fn thumb_cache_sanitizes_keys_and_evicts_l2() {
    let sanitized = ThumbCache::sanitize_key("../../etc/passwd");
    assert!(!sanitized.contains('/'));
    assert!(!sanitized.starts_with('.'));

    let dir = tempdir().unwrap();
    let cache = ThumbCache::new_at_dir(dir.path().to_path_buf(), 100);
    cache.put("a", vec![1u8; 60]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    cache.put("b", vec![2u8; 60]);

    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("webp"))
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file_name().to_string_lossy(), "b.webp");
}

struct MockBulkLink {
    server_stream: Mutex<Option<tokio::io::DuplexStream>>,
}

#[async_trait]
impl UsbLink for MockBulkLink {
    async fn ensure_forwarded(&self, _serial: &str) -> anyhow::Result<u16> {
        Ok(0)
    }
    async fn open_channel(&self, _serial: &str) -> anyhow::Result<Box<dyn AsyncStream>> {
        let stream = self.server_stream.lock().await.take().unwrap();
        Ok(Box::new(stream))
    }
}

#[tokio::test]
async fn chunked_batch_pull_handles_large_multi_frame_file() {
    // 6 MB file streamed as 1 MB frames (verifies >4 MB chunked path)
    let file_size: usize = 6 * 1024 * 1024;
    let payload: Vec<u8> = (0..file_size).map(|i| (i % 251) as u8).collect();
    let expected_hash = xxh64_bytes(&payload);

    let (client_stream, mut server_stream) = tokio::io::duplex(256 * 1024);
    let mock_link: Arc<dyn UsbLink> = Arc::new(MockBulkLink {
        server_stream: Mutex::new(Some(client_stream)),
    });
    let client = Arc::new(UsbBinaryClient::new(mock_link, "TESTSERIAL".to_string()));

    let payload_clone = payload.clone();
    let server_task = tokio::spawn(async move {
        let req = read_frame(&mut server_stream).await.unwrap();
        assert_eq!(req.op_code, OP_BATCH_PULL);

        let mut meta = Vec::with_capacity(20);
        meta.extend_from_slice(&0u32.to_be_bytes());
        meta.extend_from_slice(&(file_size as u64).to_be_bytes());
        meta.extend_from_slice(&1_700_000_000_000i64.to_be_bytes());
        write_frame(&mut server_stream, OP_BATCH_PULL, FLAG_RESPONSE, &meta)
            .await
            .unwrap();

        for chunk in payload_clone.chunks(1024 * 1024) {
            write_frame(&mut server_stream, OP_BATCH_PULL, FLAG_RESPONSE, chunk)
                .await
                .unwrap();
        }
        write_frame(
            &mut server_stream,
            OP_BATCH_PULL,
            FLAG_RESPONSE,
            &expected_hash.to_be_bytes(),
        )
        .await
        .unwrap();
        write_frame(
            &mut server_stream,
            OP_BATCH_PULL,
            FLAG_RESPONSE | FLAG_END_OF_STREAM,
            &[],
        )
        .await
        .unwrap();
    });

    let dir = tempdir().unwrap();
    let dest = dir.path().join("4k_video.mp4");
    let specs = vec![PullSpec {
        android_path: "/storage/emulated/0/DCIM/4k_video.mp4".to_string(),
        mac_dest_path: dest.clone(),
        expected_size: file_size as u64,
    }];

    let count = execute_batch_pull(
        client,
        "tid-1".to_string(),
        specs,
        ConflictPolicy::Replace,
        false,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .await
    .unwrap();

    server_task.await.unwrap();
    assert_eq!(count, 1);
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
}
