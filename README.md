# CableBridge

A high-speed, USB-only file manager for **Android & macOS** that replaces Android's legacy MTP protocol with a custom dual-channel binary protocol over USB (`localabstract:cablebridge` / `fastfiles` via ADB forwarding).

## Features

- **Dual-Channel Binary Protocol:** Separate Control (directory listings, thumbnails, file ops, QuickLook range streaming) and Bulk (`BATCH_PULL` / `BATCH_PUSH`) channels so large video transfers never stall browsing.
- **USB Link Speed Diagnostics:** Detects USB 2.0 (480 Mbps), USB 3.2 Gen 1 (5 Gbps), and USB 3.2 Gen 2 (10 Gbps) link speeds on attach.
- **On-Device Thumbnail Engine (Android):** 4-worker bounded extractor generating 320px/1600px WebP thumbnails for photos, RAW `.dng`/`.arw`/`.cr3`, videos, PDFs, Office docs (`.docx`, `.pptx`, `.xlsx`), and APKs, backed by a 250 MB LRU disk cache.
- **Local L1/L2 Caching (macOS):** `phone-thumb://` and `phone-stream://` custom Tauri protocols with RAM LRU + disk caching and instant QuickLook video scrubbing.
- **Dual-Pane & Windows-Style Clipboard:** Single or Dual-Pane (`Cmd+\`) workspace with marquee selection, `Cmd/Ctrl + C/X/V/A/Z`, 45% opacity Cut ghosting, `.part` + `xxHash64` + `fsync` crash-safe moves, `NSPasteboard` Finder integration, and Finder drag-and-drop uploads.

## Project Structure

```text
├── protocol-spec/       # Binary v1 framing & MessagePack specification
├── android-agent/       # Kotlin Android companion service (Gradle)
└── mac-client/          # Tauri 2 (Rust + React 19 + TypeScript + Tailwind)
```

## Prerequisites

- **macOS:** Rust (`cargo`), Node.js 20+, and `adb` (`brew install android-platform-tools`).
- **Android:** Android SDK (API 35) & Gradle; USB Debugging enabled on the phone.

## Quick Start

### 1. Build & Install the Android Agent

```bash
cd android-agent
gradle assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Open **CableBridge** on your Android device and grant **All Files Access**.

### 2. Run the macOS Client

```bash
cd mac-client
npm install
npm run tauri dev
```

## Running Tests

```bash
# Android unit tests
cd android-agent && gradle testDebugUnitTest

# Rust backend tests
cd mac-client/src-tauri && cargo test

# Frontend type-check & bundle
cd mac-client && npm run build
```

## License

MIT — see [LICENSE](LICENSE).
