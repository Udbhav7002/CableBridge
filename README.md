<div align="center">

# CableBridge

**High-speed, USB-only Android ↔ macOS file manager replacing legacy MTP with a custom 3-channel binary protocol.**

[![CI](https://github.com/Udbhav7002/CableBridge/actions/workflows/ci.yml/badge.svg)](https://github.com/Udbhav7002/CableBridge/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Udbhav7002/CableBridge?include_prereleases&label=release)](https://github.com/Udbhav7002/CableBridge/releases/tag/v1.0.0)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-macOS%2012%2B%20%7C%20Android%2010%2B-informational)

[Download v1.0.0](https://github.com/Udbhav7002/CableBridge/releases/tag/v1.0.0) · [Protocol Spec](protocol-spec/binary_v1.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

</div>

---

## Why CableBridge?

Android's built-in MTP protocol is slow, drops large transfers, and freezes Finder-style browsing. **CableBridge** runs a lightweight, strictly local binary protocol over USB (`localabstract:cablebridge`) so browsing, thumbnails, QuickLook scrubbing, and large 4K video transfers stay fast, responsive, and integrity-verified.

## Highlights

- **3-Channel Binary Protocol:** Separate **Control** (listings, metadata, file ops, heartbeats), **Media** (`GET_THUMB`, `STREAM_RANGE`), and **Bulk** (`BATCH_PULL` / `BATCH_PUSH`) channels prevent large transfers or photo scrolling from blocking each other.
- **Integrity-Verified Transfers:** Files `>4 MB` stream in `1 MB` sub-frames with `.part` staging, `xxHash64` checksums, `fsync`, and atomic replacement (tested with `72 MB+` pulls on Pixel 10a / Android 17).
- **USB Link Diagnostics:** Detects USB 2.0 (480 Mbps), USB 3.2 Gen 1 (5 Gbps), and USB 3.2 Gen 2 (10 Gbps) link speeds and surfaces `unauthorized`, `offline`, and missing-`adb` states explicitly.
- **Fast On-Device Media Indexing & Thumbnails:** Indexed `MediaStore` Camera queries (~`102 ms` for 710 photos on Pixel 10a) and a 4-worker WebP thumbnail engine for photos, RAW (`.dng`/`.arw`/`.cr3`), videos, PDFs, Office docs, and APKs.
- **Dual-Pane & Desktop Ergonomics:** Single or Dual-Pane (`Cmd+\`), `Cmd/Ctrl + C/X/V/A/Z`, `F2` rename, `Enter`-to-confirm delete modal, conflict resolution modal (`Ask` / `Skip` / `Keep Both` / `Replace`), `rAF`-smooth marquee selection, `NSPasteboard` Finder copy/paste, and drag-and-drop uploads.
- **100% Local & Hardened:** Zero cloud uploads, zero telemetry, peer-UID socket auth (ADB shell/root/self only), and canonical `PathGuard` traversal protection on Android.

## Download & Quick Start (v1.0.0 Early Preview)

Grab the latest builds from **[GitHub Releases](https://github.com/Udbhav7002/CableBridge/releases/tag/v1.0.0)**:

1. Download **`CableBridge_1.0.0_aarch64.dmg`** (Apple Silicon — includes bundled universal `adb` and the companion APK).
2. Drag **CableBridge** to **Applications**.
   *(Because this early preview isn't Apple-notarized yet, if Gatekeeper blocks first launch, open **System Settings → Privacy & Security → Open Anyway**.)*
3. On your Android phone (Android 10+): enable **Developer Options → USB Debugging**, connect via a **USB data cable**, and tap **Allow**.
4. Click **Install & Open on Phone** inside CableBridge (or install `CableBridge-1.0.0-android-debug.apk` manually), grant **All Files Access**, and start transferring.

## Project Structure

```text
├── .github/             # CI workflow, issue forms & PR template
├── protocol-spec/       # Binary v2 framing & MessagePack specification
├── android-agent/       # Kotlin Android companion app (com.cablebridge.agent)
├── mac-client/          # Tauri 2 (Rust + React 19 + TypeScript + Tailwind)
└── scripts/             # Bundle staging helper (prepare_bundle.sh)
```

## Build From Source

### Prerequisites
- **macOS:** Rust (`cargo`), Node.js `22+`, Xcode Command Line Tools, and `adb` (`brew install android-platform-tools`).
- **Android:** JDK `17+`, Android SDK (`API 35`), and Gradle.

```bash
# 1. Build & install the Android companion
cd android-agent
gradle testDebugUnitTest assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk

# 2. Run the macOS app in dev mode
cd ../mac-client
npm ci
npm run tauri dev

# 3. Stage bundled adb + APK and build the macOS .app / .dmg
cd ..
./scripts/prepare_bundle.sh
cd mac-client && npm run tauri build
```

For signed Android release builds, set `CABLEBRIDGE_KEYSTORE_PATH`, `CABLEBRIDGE_KEYSTORE_PASSWORD`, `CABLEBRIDGE_KEY_ALIAS`, and `CABLEBRIDGE_KEY_PASSWORD` before running `gradle assembleRelease`.

## Running Tests

```bash
# Frontend type-check, bundle & unit tests
cd mac-client && npm run build && npm test

# Rust lint & integration tests
cd mac-client/src-tauri && cargo clippy --all-targets -- -D warnings && cargo test

# Android unit tests
cd android-agent && gradle testDebugUnitTest
```

## Known Limitations (v1.0 Early Preview)
- Prebuilt macOS `.dmg` is **Apple Silicon (`aarch64`)** and not yet Apple-notarized.
- Android APK is **debug-signed** and not yet published on Google Play.
- First-time setup currently requires **USB Debugging**; zero-developer-options transport (AOA 2.0 / Wi-Fi QR fallback) is on the roadmap.
- Redistribution of bundled `adb` should be reviewed against Android SDK Platform-Tools licensing before wide commercial distribution.

## Contributing & Community

- Read [CONTRIBUTING.md](CONTRIBUTING.md) to send PRs or report issues.
- Review [SECURITY.md](SECURITY.md) for responsible disclosure and the local trust model.
- Read [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) and [CHANGELOG.md](CHANGELOG.md).

## License

MIT — see [LICENSE](LICENSE).
