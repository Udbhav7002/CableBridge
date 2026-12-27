# CableBridge

A high-speed, USB-only file manager for **Android & macOS** that replaces Android's legacy MTP protocol with a custom 3-channel binary protocol over USB (`localabstract:cablebridge` via ADB forwarding with peer-UID verification).

## Features

- **3-Channel Binary Protocol:** Separate Control (directory listings, metadata, file ops, heartbeats), Media (`GET_THUMB`, `STREAM_RANGE`), and Bulk (`BATCH_PULL` / `BATCH_PUSH`) channels so large transfers and thumbnail scrolling never stall each other.
- **Chunked Integrity-Verified Transfers:** Files larger than 4 MB stream in 1 MB sub-frames with `.part` staging, `xxHash64` verification, atomic replacement, and `fsync`.
- **USB Link Speed Diagnostics:** Detects USB 2.0 (480 Mbps), USB 3.2 Gen 1 (5 Gbps), and USB 3.2 Gen 2 (10 Gbps) link speeds on attach and surfaces `unauthorized` / `offline` / missing-`adb` states explicitly.
- **On-Device Thumbnail Engine (Android):** 4-worker bounded extractor generating 320px/1600px WebP thumbnails for photos, RAW `.dng`/`.arw`/`.cr3`, videos, PDFs, Office docs, and APKs, backed by a 250 MB LRU disk cache.
- **Local L1/L2 Caching (macOS):** `phone-thumb://` and `phone-stream://` custom Tauri protocols with RAM LRU + bounded 500 MB disk cache, dynamic MIME detection, and RFC-compliant HTTP `Range` responses.
- **Dual-Pane & Windows-Style Clipboard:** Single or Dual-Pane (`Cmd+\`) workspace with marquee selection, `Cmd/Ctrl + C/X/V/A/Z`, `F2` rename, delete confirmation on Android, conflict resolution modal, 45% opacity Cut ghosting, `NSPasteboard` Finder integration, and Finder drag-and-drop uploads.

## Project Structure

```text
├── .github/workflows/   # CI for macOS frontend, Rust backend, and Android agent
├── protocol-spec/       # Binary v2 framing & MessagePack specification
├── android-agent/       # Kotlin Android companion service (com.cablebridge.agent)
└── mac-client/          # Tauri 2 (Rust + React 19 + TypeScript + Tailwind)
```

## Prerequisites

- **macOS:** Rust (`cargo`), Node.js 22+, and `adb` (`brew install android-platform-tools`) or bundled `Contents/Resources/bin/adb`.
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
npm ci
npm run tauri dev
```

### 3. Build macOS Release Bundle (`.app` / `.dmg`)

Bundle the universal `adb` helper and Android companion APK into the macOS app first, then build:

```bash
./scripts/prepare_bundle.sh
cd mac-client
npm run tauri build
```

For Android signed release builds, set `CABLEBRIDGE_KEYSTORE_PATH`, `CABLEBRIDGE_KEYSTORE_PASSWORD`, `CABLEBRIDGE_KEY_ALIAS`, and `CABLEBRIDGE_KEY_PASSWORD` before running `gradle assembleRelease`.

## Running Tests

```bash
# Android unit tests
cd android-agent && gradle testDebugUnitTest

# Rust backend tests
cd mac-client/src-tauri && cargo test

# Frontend type-check, build, and unit tests
cd mac-client && npm run build && npm test
```

## License

MIT — see [LICENSE](LICENSE).
