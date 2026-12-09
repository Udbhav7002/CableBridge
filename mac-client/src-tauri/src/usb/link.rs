use anyhow::{Context, Result};
use async_trait::async_trait;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::process::Command;

pub trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum UsbSpeedTier {
    Usb3Gen2, // 10 Gbps
    Usb3Gen1, // 5 Gbps
    Usb2,     // 480 Mbps
    Unknown,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConnectedDevice {
    pub serial: String,
    pub model: String,
    pub speed: UsbSpeedTier,
    pub link_label: String,
}

#[async_trait]
pub trait UsbLink: Send + Sync {
    async fn ensure_forwarded(&self, serial: &str) -> Result<u16>;
    async fn open_channel(&self, serial: &str) -> Result<Box<dyn AsyncStream>>;
}

/// Stage 1 UsbLink: Uses bundled (or PATH) `adb` to forward
/// `tcp:<port>` -> `localabstract:fastfiles`, bypassing Android TCP/IP stack.
pub struct AdbLink {
    pub adb_path: PathBuf,
    pub local_port: u16,
}

impl AdbLink {
    pub fn new(local_port: u16) -> Self {
        let adb_path = resolve_adb_binary();
        Self {
            adb_path,
            local_port,
        }
    }
}

pub fn resolve_adb_binary() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(macos_dir) = exe.parent() {
            let bundled = macos_dir.join("../Resources/bin/adb");
            if bundled.exists() {
                return bundled;
            }
        }
    }
    let fallback = PathBuf::from("/opt/homebrew/bin/adb");
    if fallback.exists() {
        return fallback;
    }
    PathBuf::from("adb")
}

#[async_trait]
impl UsbLink for AdbLink {
    async fn ensure_forwarded(&self, serial: &str) -> Result<u16> {
        let port_spec = format!("tcp:{}", self.local_port);
        let output = Command::new(&self.adb_path)
            .args(["-s", serial, "forward", &port_spec, "localabstract:fastfiles"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("Failed to execute adb forward")?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("adb forward failed: {}", err.trim());
        }
        Ok(self.local_port)
    }

    async fn open_channel(&self, serial: &str) -> Result<Box<dyn AsyncStream>> {
        let port = self.ensure_forwarded(serial).await?;
        let addr = format!("127.0.0.1:{port}");
        let stream = TcpStream::connect(&addr)
            .await
            .with_context(|| format!("Failed to connect to forwarded socket {addr}"))?;
        let _ = stream.set_nodelay(true);
        Ok(Box::new(stream))
    }
}

/// Stage 2 UsbLink descriptor: detects Android ADB USB interface (0xFF/0x42/0x01)
/// directly via `nusb` for hardware link-speed diagnostics & future bare-metal bulk I/O.
pub fn detect_adb_usb_speeds() -> Vec<(Option<String>, UsbSpeedTier)> {
    let mut out = Vec::new();
    if let Ok(devices) = nusb::list_devices() {
        for dev in devices {
            let has_adb_iface = dev.interfaces().any(|iface| {
                iface.class() == 0xFF && iface.subclass() == 0x42 && iface.protocol() == 0x01
            });
            if has_adb_iface {
                let tier = match dev.speed() {
                    Some(nusb::Speed::SuperPlus) => UsbSpeedTier::Usb3Gen2,
                    Some(nusb::Speed::Super) => UsbSpeedTier::Usb3Gen1,
                    Some(nusb::Speed::High) | Some(nusb::Speed::Full) | Some(nusb::Speed::Low) => {
                        UsbSpeedTier::Usb2
                    }
                    _ => UsbSpeedTier::Unknown,
                };
                out.push((dev.serial_number().map(|s| s.to_string()), tier));
            }
        }
    }
    out
}
