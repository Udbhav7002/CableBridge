use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSString, NSURL};
use std::path::PathBuf;

pub fn get_pasteboard_change_count() -> isize {
    let pb = NSPasteboard::generalPasteboard();
    pb.changeCount()
}

/// Reads local `file://` URLs from macOS NSPasteboard (e.g. copied in Finder via Cmd+C).
pub fn read_finder_file_urls() -> Vec<PathBuf> {
    let pb = NSPasteboard::generalPasteboard();
    let mut paths = Vec::new();
    let file_url_type = NSString::from_str("public.file-url");

    if let Some(items) = pb.pasteboardItems() {
        for item in items {
            if let Some(url_str) = item.stringForType(&file_url_type) {
                let s = url_str.to_string();
                if let Ok(parsed) = url::Url::parse(&s) {
                    if let Ok(path) = parsed.to_file_path() {
                        paths.push(path);
                    }
                }
            }
        }
    }
    paths
}

/// Writes local `file://` URLs to macOS NSPasteboard so Cmd+V in Finder works.
pub fn write_file_urls_to_pasteboard(paths: &[PathBuf]) -> isize {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();

    let mut urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = Vec::with_capacity(paths.len());
    for p in paths {
        let path_str = NSString::from_str(&p.to_string_lossy());
        let nsurl = NSURL::fileURLWithPath(&path_str);
        urls.push(ProtocolObject::from_retained(nsurl));
    }
    let arr = NSArray::from_retained_slice(&urls);
    pb.writeObjects(&arr);
    pb.changeCount()
}
