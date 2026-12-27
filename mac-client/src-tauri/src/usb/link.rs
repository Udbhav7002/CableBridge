use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::Mutex;

pub const ANDROID_SOCKET_NAME: &str = "cablebridge";

pub trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum UsbSpeedTier {
    Usb3Gen2, // 10 Gbps
    Usb3Gen1, // 5 Gbps
    Usb2,     // 480 Mbps
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdbStatus {
    pub available: bool,
    pub path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedDevice {
    pub serial: String,
    pub model: String,
    pub speed: UsbSpeedTier,
    pub link_label: String,
    pub state: String,
    pub hint: Option<String>,
}

#[async_trait]
pub trait UsbLink: Send + Sync {
    async fn ensure_forwarded(&self, serial: &str) -> Result<u16>;
    async fn open_channel(&self, serial: &str) -> Result<Box<dyn AsyncStream>>;
    async fn invalidate_forward(&self, _serial: &str) {}
}

/// Resolves the `adb` binary across bundled app resources, env overrides,
/// Homebrew (Apple Silicon & Intel), Android SDK, and `PATH`.
pub fn resolve_adb_binary_checked() -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(explicit) = std::env::var("CABLEBRIDGE_ADB_PATH") {
        if !explicit.trim().is_empty() {
            candidates.push(PathBuf::from(explicit));
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(macos_dir) = exe.parent() {
            candidates.push(macos_dir.join("../Resources/bin/adb"));
            candidates.push(macos_dir.join("adb"));
        }
    }

    candidates.push(PathBuf::from("/opt/homebrew/bin/adb"));
    candidates.push(PathBuf::from("/usr/local/bin/adb"));

    for env_key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(sdk) = std::env::var(env_key) {
            candidates.push(PathBuf::from(sdk).join("platform-tools/adb"));
        }
    }

    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("Library/Android/sdk/platform-tools/adb"));
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("adb"));
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err("adb binary not found. Bundle platform-tools in Contents/Resources/bin/adb or install android-platform-tools.".to_string())
}

pub fn resolve_adb_binary() -> PathBuf {
    resolve_adb_binary_checked().unwrap_or_else(|_| PathBuf::from("adb"))
}

pub fn check_adb_status() -> AdbStatus {
    match resolve_adb_binary_checked() {
        Ok(path) => AdbStatus {
            available: true,
            path: Some(path.to_string_lossy().to_string()),
            error: None,
        },
        Err(err) => AdbStatus {
            available: false,
            path: None,
            error: Some(err),
        },
    }
}

pub fn parse_forwarded_port(stdout: &str) -> Option<u16> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(|line| line.parse::<u16>().ok())
        .filter(|port| *port > 0)
}

pub fn resolve_bundled_apk() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(macos_dir) = exe.parent() {
            let bundled = macos_dir.join("../Resources/android/cablebridge-agent.apk");
            if bundled.is_file() {
                return Some(bundled);
            }
        }
    }
    None
}

/// Manages per-device ephemeral `adb forward tcp:0 localabstract:cablebridge`
/// tunnels so multiple Android devices never collide on a hardcoded port.
pub struct AdbLink {
    ports: Mutex<HashMap<String, u16>>,
}

impl Default for AdbLink {
    fn default() -> Self {
        Self::new()
    }
}

impl AdbLink {
    pub fn new() -> Self {
        Self {
            ports: Mutex::new(HashMap::new()),
        }
    }

    pub async fn install_apk(&self, serial: &str, apk_path: &PathBuf) -> Result<()> {
        let adb = resolve_adb_binary_checked().map_err(|e| anyhow!(e))?;
        let output = Command::new(&adb)
            .args(["-s", serial, "install", "-r"])
            .arg(apk_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("Failed to execute adb install")?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let out = String::from_utf8_lossy(&output.stdout);
            anyhow::bail!("adb install failed: {} {}", err.trim(), out.trim());
        }
        Ok(())
    }

    pub async fn launch_agent(&self, serial: &str) -> Result<()> {
        let adb = resolve_adb_binary_checked().map_err(|e| anyhow!(e))?;
        let output = Command::new(&adb)
            .args([
                "-s",
                serial,
                "shell",
                "am",
                "start",
                "-n",
                "com.cablebridge.agent/com.fastfiles.MainActivity",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("Failed to execute adb shell am start")?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Failed to launch CableBridge on phone: {}", err.trim());
        }
        Ok(())
    }
}

#[async_trait]
impl UsbLink for AdbLink {
    async fn ensure_forwarded(&self, serial: &str) -> Result<u16> {
        if let Some(port) = self.ports.lock().await.get(serial).copied() {
            return Ok(port);
        }

        let adb = resolve_adb_binary_checked().map_err(|e| anyhow!(e))?;
        let socket_spec = format!("localabstract:{ANDROID_SOCKET_NAME}");
        let output = Command::new(&adb)
            .args(["-s", serial, "forward", "tcp:0", &socket_spec])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("Failed to execute adb forward")?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("adb forward failed: {}", err.trim());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let port = parse_forwarded_port(&stdout)
            .ok_or_else(|| anyhow!("Unexpected adb forward output: {}", stdout.trim()))?;

        self.ports.lock().await.insert(serial.to_string(), port);
        Ok(port)
    }

    async fn invalidate_forward(&self, serial: &str) {
        let removed = self.ports.lock().await.remove(serial);
        if let (Some(port), Ok(adb)) = (removed, resolve_adb_binary_checked()) {
            let _ = Command::new(&adb)
                .args(["-s", serial, "forward", "--remove", &format!("tcp:{port}")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .await;
        }
    }

    async fn open_channel(&self, serial: &str) -> Result<Box<dyn AsyncStream>> {
        let port = self.ensure_forwarded(serial).await?;
        let addr = format!("127.0.0.1:{port}");
        match TcpStream::connect(&addr).await {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                Ok(Box::new(stream))
            }
            Err(first_err) => {
                // Forward may be stale after cable replug or sleep — recreate once.
                self.invalidate_forward(serial).await;
                let fresh_port = self.ensure_forwarded(serial).await?;
                let fresh_addr = format!("127.0.0.1:{fresh_port}");
                let stream = TcpStream::connect(&fresh_addr).await.with_context(|| {
                    format!("Failed to connect to forwarded socket {fresh_addr} (initial: {first_err})")
                })?;
                let _ = stream.set_nodelay(true);
                Ok(Box::new(stream))
            }
        }
    }
}

/// Detects Android ADB USB interface (0xFF/0x42/0x01) directly via `nusb`
/// for hardware link-speed diagnostics.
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
