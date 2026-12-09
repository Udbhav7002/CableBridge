# FastFiles Binary Wire Protocol v1 (`binary_v1`)

Transport: Dual persistent stream connections over USB (`localabstract:fastfiles` via ADB forward or direct `nusb` USB bulk).
- **Channel 1 (Control & Thumbnails):** Low-latency directory listings, metadata, thumbnails, file ops, range streaming, and FS event push.
- **Channel 2 (Bulk Data):** Dedicated raw byte streaming for `BATCH_PULL` and `BATCH_PUSH`.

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
- `PayloadLen`: Unsigned 32-bit big-endian length of following payload bytes.

## 2. OpCodes

| OpCode | Name | Request Payload | Response Payload |
| --- | --- | --- | --- |
| `0x00` | `PING` | Empty | Empty (`FLAG_RESPONSE \| FLAG_HEARTBEAT`) |
| `0x01` | `GET_INFO` | Empty | MessagePack map: `model`, `androidVersion`, `sdkInt`, `batteryLevel`, `totalBytes`, `freeBytes`, `rootPath` |
| `0x02` | `LIST_DIR` | MessagePack `{ path: String, sortBy: String, sortDesc: Bool, showHidden: Bool }` | MessagePack array of entries `{ name, path, isDir, size, mtimeMs, mime, thumbKey }` |
| `0x03` | `LIST_VIRTUAL` | MessagePack `{ category: String, showHidden: Bool }` (`camera`, `raw`, `screenshots`, `downloads`, `docs`, `large`) | MessagePack array of entries (same schema as `LIST_DIR`) |
| `0x04` | `GET_THUMB` | MessagePack `{ thumbKey: u64, path: String, maxDim: u32 }` | Raw `image/webp` bytes |
| `0x05` | `STREAM_RANGE` | MessagePack `{ path: String, offset: u64, length: u32 }` | Raw file byte slice (up to `length`) |
| `0x10` | `BATCH_PULL` | MessagePack `{ items: [{ path: String, resumeOffset: u64 }] }` | Continuous stream of item chunks: `[u32 index][u64 total_len][i64 mtime_ms][raw bytes...][u64 xxhash64]` |
| `0x11` | `BATCH_PUSH` | MessagePack `{ items: [{ destPath: String, size: u64, mtimeMs: i64 }] }` followed by item data frames `[u32 index][u64 len][i64 mtime_ms][raw bytes...][u64 xxhash64]` | Per-file ACK MessagePack `{ index: u32, status: u8, verifiedSize: u64, xxhash64: u64, error: String? }` |
| `0x20` | `FILE_OPS` | MessagePack `{ action: String, sources: [String], dest: String?, newName: String? }` (`MOVE`, `COPY`, `RENAME`, `MKDIR`, `DELETE`) | MessagePack `{ ok: Bool, affected: u32, error: String?, entries: [...] }` |
| `0x30` | `FS_EVENTS` | MessagePack `{ subscribe: Bool }` | Server-pushed event frames `{ kind: String, path: String }` (`CREATED`, `DELETED`, `MODIFIED`) |

## 3. Batch Streaming Layout (`BATCH_PULL` / `BATCH_PUSH`)

For each file in the batch manifest, a single framing header (`OpCode = 0x10` or `0x11`) carries the file metadata header `[u32 index][u64 byte_len][i64 mtime_ms]` followed by raw file bytes (in 1–2 MB chunks or single stream) and terminated by `[u64 xxhash64]` (64-bit xxHash with seed `0`). A final frame with `FLAG_END_OF_STREAM` signals batch completion.
