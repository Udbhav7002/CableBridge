# CableBridge Binary Wire Protocol v2 (`binary_v1`)

Transport: Three persistent stream connections over USB (`localabstract:cablebridge` via ADB forward with peer-UID verification restricting access to ADB shell/root/self):
- **Channel 1 (Control):** Low-latency directory listings, metadata, file ops, and heartbeats.
- **Channel 2 (Media):** Thumbnails (`GET_THUMB`) and QuickLook range streaming (`STREAM_RANGE`) so gallery scrolling never blocks control ops.
- **Channel 3 (Bulk Data):** Dedicated raw byte streaming for `BATCH_PULL` and `BATCH_PUSH`.

## 1. Frame Header (8 Bytes, Big-Endian)

```text
+---------------+---------------+---------------+---------------+
| Magic (0xFA)  | OpCode (u8)   | Flags (u16 BE)                |
+---------------+---------------+-------------------------------+
| PayloadLen (u32 BE)                                           |
+---------------------------------------------------------------+
| Payload Bytes (0 .. PayloadLen)                               |
+---------------------------------------------------------------+
```

- `Magic`: Always `0xFA`.
- `OpCode`: Command or response identifier.
- `Flags`:
  - `0x0001`: `FLAG_RESPONSE` (frame is a response)
  - `0x0002`: `FLAG_ERROR` (payload is UTF-8 error message)
  - `0x0004`: `FLAG_END_OF_STREAM` (terminates multi-frame streams)
  - `0x0008`: `FLAG_HEARTBEAT` (keepalive ping/pong)
- `PayloadLen`: Unsigned 32-bit big-endian length of following payload bytes (max 64 MB safety cap per frame).

## 2. OpCodes

| OpCode | Name | Request Payload | Response Payload |
| --- | --- | --- | --- |
| `0x00` | `PING` | Empty | Empty (`FLAG_RESPONSE \| FLAG_HEARTBEAT`) |
| `0x01` | `GET_INFO` | Empty | MessagePack map: `model`, `androidVersion`, `sdkInt`, `batteryLevel`, `totalBytes`, `freeBytes`, `rootPath`, `protocolVersion`, `appVersion` |
| `0x02` | `LIST_DIR` | MessagePack `{ path: String, sortBy: String, sortDesc: Bool, showHidden: Bool }` | MessagePack array of entries `{ name, path, isDir, size, mtimeMs, mime, thumbKey: String }` |
| `0x03` | `LIST_VIRTUAL` | MessagePack `{ category: String, showHidden: Bool }` (`camera`, `raw`, `screenshots`, `downloads`, `docs`, `large`) | MessagePack array of entries (same schema as `LIST_DIR`) |
| `0x04` | `GET_THUMB` | MessagePack `{ thumbKey: String, path: String, maxDim: u32 }` | Raw `image/webp` bytes |
| `0x05` | `STREAM_RANGE` | MessagePack `{ path: String, offset: u64, length: u32 }` | Raw file byte slice (up to `length`, max 4 MB) |
| `0x10` | `BATCH_PULL` | MessagePack `{ items: [{ path: String, resumeOffset: u64 }] }` | Per-item single frame (if `<= 4 MB`) or chunked stream (`> 4 MB`): header `[u32 index][u64 remaining_len][i64 mtime_ms]`, 1 MB data frames, trailing `[u64 xxhash64]` |
| `0x11` | `BATCH_PUSH` | MessagePack `{ items: [{ destPath: String, size: u64, mtimeMs: i64, isDir: Bool?, conflictPolicy: String? }] }` followed by chunked data frames and trailing `[u64 xxhash64]` | Per-file ACK MessagePack `{ index: u32, status: u8, verifiedSize: u64, xxhash64: u64, error: String? }` |
| `0x20` | `FILE_OPS` | MessagePack `{ action: String, sources: [String], dest: String?, newName: String? }` (`MOVE`, `COPY`, `RENAME`, `MKDIR`, `DELETE`, `EXISTS`) | MessagePack `{ ok: Bool, affected: u32, error: String?, entries: [String] }` |
| `0x30` | `FS_EVENTS` | Reserved — requires a dedicated event channel (rejected on synchronous RPC streams) | Event frames `{ kind: String, path: String }` (`CREATED`, `DELETED`, `MODIFIED`) |

## 3. Batch Streaming Layout (`BATCH_PULL` / `BATCH_PUSH`)

- For `BATCH_PULL` items with `remaining_len <= 4 MB`, a single frame carries `[u32 index][u64 remaining_len][i64 mtime_ms][raw bytes...][u64 xxhash64]`.
- For `BATCH_PULL` items with `remaining_len > 4 MB`, the server sends a 20-byte metadata frame `[u32 index][u64 remaining_len][i64 mtime_ms]`, followed by `1 MB` data frames totaling `remaining_len` bytes, followed by an 8-byte `[u64 xxhash64]` frame.
- `xxHash64` always uses seed `0`. A final frame with `FLAG_END_OF_STREAM` signals batch completion.
- All file paths are canonicalized on Android and rejected if outside the shared storage root.
