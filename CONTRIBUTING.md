# Contributing to CableBridge

Thank you for helping improve CableBridge! Bug reports, documentation improvements, performance wins, and pull requests are all welcome.

## Development Setup

### Prerequisites
- **macOS (12+):** Rust (`cargo`), Node.js `22+`, Xcode Command Line Tools, and `adb` (`brew install android-platform-tools`).
- **Android:** JDK `17+`, Android SDK (`API 35`), and Gradle. Enable **Developer Options → USB Debugging** on your test device.

### Repository Layout
```text
├── .github/             # CI workflow, issue forms, PR template
├── protocol-spec/       # Binary v2 wire framing & MessagePack spec
├── android-agent/       # Kotlin companion service (com.cablebridge.agent)
├── mac-client/          # Tauri 2 desktop client (Rust + React 19 + TS + Tailwind)
└── scripts/             # Packaging helpers (prepare_bundle.sh)
```

### Running Locally
```bash
# 1. Build & install the Android companion
cd android-agent
gradle testDebugUnitTest assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk

# 2. Run the macOS desktop app
cd ../mac-client
npm ci
npm run tauri dev
```

*Note:* If you run `cargo test` or `tauri build` on a fresh clone, run `./scripts/prepare_bundle.sh` first (or create stub files at `mac-client/src-tauri/resources/bin/adb` and `mac-client/src-tauri/resources/android/cablebridge-agent.apk` when only running Rust unit tests).

## Verification Checklist Before Opening a PR
Run the checks for every layer you touched:

```bash
# Frontend
cd mac-client && npm run build && npm test

# Rust backend
cd mac-client/src-tauri && cargo clippy --all-targets -- -D warnings && cargo test

# Android agent
cd android-agent && gradle testDebugUnitTest assembleDebug
```

## Guidelines
- Keep pull requests focused on one clear change.
- Update [protocol-spec/binary_v1.md](protocol-spec/binary_v1.md) whenever wire framing or MessagePack fields change.
- Add regression tests for bug fixes (especially around framing, path safety, conflict policies, and transfer integrity).
- Never commit `.apk`, `.dmg`, `adb` binaries, keystores, or personal device logs.
- Be kind and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security Issues
Please do **not** open public issues for security vulnerabilities. Follow [SECURITY.md](SECURITY.md) instead.
