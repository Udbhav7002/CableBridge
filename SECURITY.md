# Security Policy

## Trust Model & Architecture
CableBridge is designed to be **USB-only and 100% local**:
- No cloud servers, telemetry, analytics, or external network requests.
- Android binds an abstract Unix socket (`localabstract:cablebridge`) and verifies `LocalSocket.peerCredentials.uid`, restricting connections to ADB shell (`UID 2000`), root (`UID 0`), or the app's own UID.
- All file paths received from the host are canonicalized on Android via `PathGuard` and rejected if outside the shared storage root.
- File transfers use `.part` staging, `xxHash64` verification, `fsync`, and atomic replacement to prevent corruption and partial overwrites.

## Supported Versions

| Version | Supported |
| --- | --- |
| `1.0.x` (latest on `main`) | Yes |
| `< 1.0.0` | No |

## Reporting a Vulnerability
If you discover a security vulnerability (path traversal, socket auth bypass, command injection, unsafe file handling, or similar), please report it privately:

1. Use **GitHub Private Vulnerability Reporting** (`Security` tab → `Report a vulnerability` on [Udbhav7002/CableBridge](https://github.com/Udbhav7002/CableBridge/security)), **or**
2. Open a minimal issue asking the maintainer for a private contact channel **without** posting exploit details publicly.

Please include:
- A clear description of the issue and affected component (`android-agent` or `mac-client`)
- Steps to reproduce (or a proof-of-concept)
- Expected vs. actual impact

We aim to acknowledge reports within **72 hours** and ship a fix as quickly as possible.
