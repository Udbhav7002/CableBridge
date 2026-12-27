# Changelog

All notable changes to CableBridge will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-12-28 (Early Preview)

### Added
- **3-Channel Binary Protocol v2:** Dedicated Control, Media (`GET_THUMB`, `STREAM_RANGE`), and Bulk (`BATCH_PULL`, `BATCH_PUSH`) channels over `localabstract:cablebridge`.
- **Self-contained macOS bundling:** `scripts/prepare_bundle.sh` stages universal `adb` and the companion APK into `CableBridge.app` / `CableBridge_1.0.0_aarch64.dmg` with multi-size `.icns` icons.
- **One-click phone setup actions:** Clear disconnected, missing-`adb`, and `unauthorized` states with `Install & Open on Phone` and `Open on Phone` buttons.
- **Transfer cancellation & conflict safety:** `cancel_transfer`, working `ConflictModal` (`ask` / `skip` / `keepBoth` / `replace`), empty-directory push support, and `ConfirmDeleteModal` (`Enter` confirm / `Esc` cancel).
- **Android companion redesign:** Edge-to-edge dark UI for Android 15–17, live connection status orb, storage meter, 3-step checklist (All Files Access, Notifications, Unrestricted Background), adaptive launcher icon, USB notification icon, and Start/Pause bridge button.
- **Security & data safety:** Peer-UID socket auth (`SHELL_UID`/root/self only), canonical `PathGuard` traversal protection, R8 minify/shrinking, env-driven release signing config, and `OP_FS_EVENTS` framing guard.
- **Performance & smoothness:** Indexed `MediaStore` Camera query (`2.2 s → 102 ms` on 710 Pixel 10a photos), 30s directory cache with stale-request guards, granular Zustand selectors + `React.memo` tiles, `rAF`-throttled marquee, 25 Hz IPC throttling, and GPU-composited animations.
- **CI & tests:** GitHub Actions workflow (`.github/workflows/ci.yml`), 11 Rust tests, 7 Android unit tests, and 4 frontend unit tests.

### Fixed
- Fixed **64 MB–2 GB `BATCH_PULL` crash** by streaming all files `>4 MB` in `1 MB` sub-frames.
- Replaced non-atomic `destFile.delete()` + `renameTo()` push overwrite with atomic `Files.move`.
- Fixed cross-volume Android `MOVE` with copy-verify-delete fallback and returned move pairs for Android Undo.
- Clamped Android navigation & breadcrumbs to `Internal Storage` and mapped Smart Roots to real paste paths.
- Replaced silent WKWebView `window.confirm()` deletes with a keyboard-friendly React modal.
- Fixed unbounded macOS `clipboard-stage` and L2 thumbnail cache disk growth (500 MB LRU cap + key sanitization).
- Fixed dynamic MIME detection and RFC-compliant HTTP `Range` handling in `phone-stream://`.
- Switched `filetime::set_file_mtime` to stdlib `File::set_times` (`FileTimes`) to eliminate Rust deprecation warnings.
