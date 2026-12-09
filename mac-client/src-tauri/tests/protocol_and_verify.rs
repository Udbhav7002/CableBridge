use fast_usb_files_lib::clipboard::state::{ClipboardItem, ClipboardManager};
use fast_usb_files_lib::transfer::verify::{
    commit_part_file, is_macos_junk, part_path_for, resolve_keep_both, xxh64_bytes,
};
use fast_usb_files_lib::usb::client::{
    encode_header, read_frame, write_frame, FLAG_RESPONSE, HEADER_SIZE, MAGIC, OP_LIST_DIR,
};
use std::io::Write;
use tempfile::tempdir;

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

    // KeepBoth should generate "photo - Copy.dng"
    let copy_path = resolve_keep_both(&dest);
    assert_eq!(copy_path.file_name().unwrap().to_str().unwrap(), "photo - Copy.dng");

    // Hash mismatch must delete .part and return Err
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
}
