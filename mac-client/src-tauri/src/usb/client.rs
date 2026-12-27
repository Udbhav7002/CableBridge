use crate::usb::link::{AsyncStream, UsbLink};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

pub const MAGIC: u8 = 0xFA;
pub const HEADER_SIZE: usize = 8;

pub const OP_PING: u8 = 0x00;
pub const OP_GET_INFO: u8 = 0x01;
pub const OP_LIST_DIR: u8 = 0x02;
pub const OP_LIST_VIRTUAL: u8 = 0x03;
pub const OP_GET_THUMB: u8 = 0x04;
pub const OP_STREAM_RANGE: u8 = 0x05;
pub const OP_BATCH_PULL: u8 = 0x10;
pub const OP_BATCH_PUSH: u8 = 0x11;
pub const OP_FILE_OPS: u8 = 0x20;
pub const OP_FS_EVENTS: u8 = 0x30;

pub const FLAG_RESPONSE: u16 = 0x0001;
pub const FLAG_ERROR: u16 = 0x0002;
pub const FLAG_END_OF_STREAM: u16 = 0x0004;
pub const FLAG_HEARTBEAT: u16 = 0x0008;

#[derive(Debug, Clone)]
pub struct Frame {
    pub op_code: u8,
    pub flags: u16,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub model: String,
    pub android_version: String,
    pub sdk_int: i32,
    pub battery_level: i32,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub root_path: String,
    #[serde(default)]
    pub protocol_version: Option<i32>,
    #[serde(default)]
    pub app_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime_ms: i64,
    pub mime: String,
    pub thumb_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpResult {
    pub ok: bool,
    pub affected: u32,
    pub error: Option<String>,
    #[serde(default)]
    pub entries: Vec<String>,
}

pub fn encode_header(op_code: u8, flags: u16, payload_len: u32) -> [u8; HEADER_SIZE] {
    let mut hdr = [0u8; HEADER_SIZE];
    hdr[0] = MAGIC;
    hdr[1] = op_code;
    hdr[2..4].copy_from_slice(&flags.to_be_bytes());
    hdr[4..8].copy_from_slice(&payload_len.to_be_bytes());
    hdr
}

pub async fn write_frame<W: AsyncWriteExt + Unpin + ?Sized>(
    writer: &mut W,
    op_code: u8,
    flags: u16,
    payload: &[u8],
) -> Result<()> {
    let hdr = encode_header(op_code, flags, payload.len() as u32);
    writer.write_all(&hdr).await?;
    if !payload.is_empty() {
        writer.write_all(payload).await?;
    }
    writer.flush().await?;
    Ok(())
}

pub async fn read_frame<R: AsyncReadExt + Unpin + ?Sized>(reader: &mut R) -> Result<Frame> {
    let mut hdr = [0u8; HEADER_SIZE];
    reader.read_exact(&mut hdr).await?;
    if hdr[0] != MAGIC {
        return Err(anyhow!("Invalid magic byte: 0x{:02X}", hdr[0]));
    }
    let op_code = hdr[1];
    let flags = u16::from_be_bytes([hdr[2], hdr[3]]);
    let len = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    if len > 64 * 1024 * 1024 {
        return Err(anyhow!("Frame too large: {len} bytes"));
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut payload).await?;
    }
    Ok(Frame {
        op_code,
        flags,
        payload,
    })
}

/// Three-channel binary protocol client:
/// - Control channel: listings, device info, file ops, 3s heartbeat
/// - Media channel: thumbnails and QuickLook range streaming (never stalls control ops)
/// - Bulk channel: dedicated BATCH_PULL / BATCH_PUSH stream
pub struct UsbBinaryClient {
    link: Arc<dyn UsbLink>,
    serial: String,
    control: Mutex<Option<Box<dyn AsyncStream>>>,
    media: Mutex<Option<Box<dyn AsyncStream>>>,
}

impl UsbBinaryClient {
    pub fn new(link: Arc<dyn UsbLink>, serial: String) -> Self {
        Self {
            link,
            serial,
            control: Mutex::new(None),
            media: Mutex::new(None),
        }
    }

    pub fn serial(&self) -> &str {
        &self.serial
    }

    pub async fn open_bulk_channel(&self) -> Result<Box<dyn AsyncStream>> {
        self.link.open_channel(&self.serial).await
    }

    async fn request_on_channel(
        &self,
        slot: &Mutex<Option<Box<dyn AsyncStream>>>,
        op_code: u8,
        payload: &[u8],
    ) -> Result<Frame> {
        let mut guard = slot.lock().await;
        if guard.is_none() {
            let stream = self.link.open_channel(&self.serial).await?;
            *guard = Some(stream);
        }

        let res = {
            let stream = guard.as_mut().unwrap();
            Self::send_and_recv(stream.as_mut(), op_code, payload).await
        };

        match res {
            Ok(frame) => Ok(frame),
            Err(first_err) => {
                // Only retry on transport errors; surface remote application errors directly.
                let err_str = first_err.to_string();
                if err_str.starts_with("Remote error") {
                    return Err(first_err);
                }
                guard.take();
                self.link.invalidate_forward(&self.serial).await;
                let mut new_stream = self.link.open_channel(&self.serial).await?;
                let frame = Self::send_and_recv(new_stream.as_mut(), op_code, payload).await?;
                *guard = Some(new_stream);
                Ok(frame)
            }
        }
    }

    async fn request_control(&self, op_code: u8, payload: &[u8]) -> Result<Frame> {
        self.request_on_channel(&self.control, op_code, payload).await
    }

    async fn request_media(&self, op_code: u8, payload: &[u8]) -> Result<Frame> {
        self.request_on_channel(&self.media, op_code, payload).await
    }

    async fn send_and_recv(
        stream: &mut dyn AsyncStream,
        op_code: u8,
        payload: &[u8],
    ) -> Result<Frame> {
        write_frame(stream, op_code, 0, payload).await?;
        let frame = read_frame(stream).await?;
        if frame.flags & FLAG_ERROR != 0 {
            let msg = String::from_utf8_lossy(&frame.payload);
            return Err(anyhow!("Remote error (op 0x{op_code:02X}): {msg}"));
        }
        Ok(frame)
    }

    pub async fn ping(&self) -> Result<()> {
        let _ = self.request_control(OP_PING, &[]).await?;
        Ok(())
    }

    pub async fn get_info(&self) -> Result<DeviceInfo> {
        let frame = self.request_control(OP_GET_INFO, &[]).await?;
        let info: DeviceInfo = rmp_serde::from_slice(&frame.payload)
            .context("Failed to decode DeviceInfo")?;
        Ok(info)
    }

    pub async fn list_dir(
        &self,
        path: &str,
        sort_by: &str,
        sort_desc: bool,
        show_hidden: bool,
    ) -> Result<Vec<AndroidEntry>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req<'a> {
            path: &'a str,
            sort_by: &'a str,
            sort_desc: bool,
            show_hidden: bool,
        }
        let payload = rmp_serde::to_vec_named(&Req {
            path,
            sort_by,
            sort_desc,
            show_hidden,
        })?;
        let frame = self.request_control(OP_LIST_DIR, &payload).await?;
        let entries: Vec<AndroidEntry> = rmp_serde::from_slice(&frame.payload)?;
        Ok(entries)
    }

    pub async fn list_virtual(
        &self,
        category: &str,
        show_hidden: bool,
    ) -> Result<Vec<AndroidEntry>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req<'a> {
            category: &'a str,
            show_hidden: bool,
        }
        let payload = rmp_serde::to_vec_named(&Req {
            category,
            show_hidden,
        })?;
        let frame = self.request_control(OP_LIST_VIRTUAL, &payload).await?;
        let entries: Vec<AndroidEntry> = rmp_serde::from_slice(&frame.payload)?;
        Ok(entries)
    }

    pub async fn get_thumb(&self, thumb_key: &str, path: &str, max_dim: u32) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req<'a> {
            thumb_key: &'a str,
            path: &'a str,
            max_dim: u32,
        }
        let payload = rmp_serde::to_vec_named(&Req {
            thumb_key,
            path,
            max_dim,
        })?;
        let frame = self.request_media(OP_GET_THUMB, &payload).await?;
        Ok(frame.payload)
    }

    pub async fn stream_range(&self, path: &str, offset: u64, length: u32) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req<'a> {
            path: &'a str,
            offset: u64,
            length: u32,
        }
        let payload = rmp_serde::to_vec_named(&Req {
            path,
            offset,
            length,
        })?;
        let frame = self.request_media(OP_STREAM_RANGE, &payload).await?;
        Ok(frame.payload)
    }

    pub async fn file_ops(
        &self,
        action: &str,
        sources: Vec<String>,
        dest: Option<String>,
        new_name: Option<String>,
    ) -> Result<FileOpResult> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req {
            action: String,
            sources: Vec<String>,
            dest: Option<String>,
            new_name: Option<String>,
        }
        let payload = rmp_serde::to_vec_named(&Req {
            action: action.to_string(),
            sources,
            dest,
            new_name,
        })?;
        let frame = self.request_control(OP_FILE_OPS, &payload).await?;
        let res: FileOpResult = rmp_serde::from_slice(&frame.payload)?;
        Ok(res)
    }
}
