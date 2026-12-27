use crate::usb::link::{
    check_adb_status, detect_adb_usb_speeds, resolve_adb_binary_checked, AdbStatus,
    ConnectedDevice, UsbSpeedTier,
};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;

pub fn parse_adb_devices_output(
    text: &str,
    usb_speeds: &[(Option<String>, UsbSpeedTier)],
) -> Vec<ConnectedDevice> {
    let mut devices = Vec::new();
    let raw_lines: Vec<&str> = text
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('*'))
        .collect();
    let single_device = raw_lines.len() == 1;

    for trimmed in raw_lines {
        let mut parts = trimmed.split_whitespace();
        let serial = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };
        let state = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };

        let mut model = serial.clone();
        for tok in parts {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            }
        }

        let speed = usb_speeds
            .iter()
            .find(|(s, _)| s.as_deref() == Some(serial.as_str()))
            .map(|(_, tier)| tier.clone())
            .or_else(|| {
                if single_device && usb_speeds.len() == 1 {
                    usb_speeds.first().map(|(_, tier)| tier.clone())
                } else {
                    None
                }
            })
            .unwrap_or(UsbSpeedTier::Unknown);

        let (link_label, hint) = match state.as_str() {
            "device" => {
                let label = match speed {
                    UsbSpeedTier::Usb3Gen2 => "USB 3.2 Gen 2 (10 Gbps) · Max Speed".to_string(),
                    UsbSpeedTier::Usb3Gen1 => "USB 3.2 Gen 1 (5 Gbps) · High Speed".to_string(),
                    UsbSpeedTier::Usb2 => {
                        "USB 2.0 (480 Mbps) — capped at ~38 MB/s; switch to a USB 3.2 data cable"
                            .to_string()
                    }
                    UsbSpeedTier::Unknown => "USB Connected".to_string(),
                };
                (label, None)
            }
            "unauthorized" => (
                "Waiting for phone approval".to_string(),
                Some("Unlock your phone, tap 'Allow USB debugging', and check 'Always allow from this computer'.".to_string()),
            ),
            "offline" => (
                "Device offline".to_string(),
                Some("Unplug and reconnect the USB cable, or toggle USB Debugging off and back on.".to_string()),
            ),
            "no" => (
                "USB permission denied".to_string(),
                Some("Check USB debugging permissions on your device and reconnect.".to_string()),
            ),
            other => (
                format!("Device state: {other}"),
                Some("Switch your phone to normal Android mode with USB Debugging enabled.".to_string()),
            ),
        };

        devices.push(ConnectedDevice {
            serial,
            model,
            speed,
            link_label,
            state,
            hint,
        });
    }

    devices
}

pub async fn list_adb_devices_with_status() -> (Vec<ConnectedDevice>, AdbStatus) {
    let status = check_adb_status();
    if !status.available {
        return (Vec::new(), status);
    }

    let adb = match resolve_adb_binary_checked() {
        Ok(p) => p,
        Err(err) => {
            return (
                Vec::new(),
                AdbStatus {
                    available: false,
                    path: None,
                    error: Some(err),
                },
            );
        }
    };

    let output = match Command::new(&adb)
        .args(["devices", "-l"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
    {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
            return (
                Vec::new(),
                AdbStatus {
                    available: true,
                    path: Some(adb.to_string_lossy().to_string()),
                    error: Some(if stderr.is_empty() {
                        "adb devices exited with an error".to_string()
                    } else {
                        stderr
                    }),
                },
            );
        }
        Err(e) => {
            return (
                Vec::new(),
                AdbStatus {
                    available: false,
                    path: Some(adb.to_string_lossy().to_string()),
                    error: Some(format!("Failed to execute adb: {e}")),
                },
            );
        }
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let usb_speeds = detect_adb_usb_speeds();
    (parse_adb_devices_output(&text, &usb_speeds), status)
}

pub async fn list_adb_devices() -> Vec<ConnectedDevice> {
    list_adb_devices_with_status().await.0
}

/// Watches connected Android devices using ADB's persistent `host:track-devices`
/// stream over `127.0.0.1:5037` for instant attach/detach and state transitions
/// (e.g. `unauthorized` -> `device`), falling back to polling when ADB server
/// is unavailable.
pub async fn run_hotplug_watcher<F>(on_change: F)
where
    F: Fn(Vec<ConnectedDevice>, AdbStatus) + Send + Sync + 'static,
{
    let mut last_snapshot: Vec<ConnectedDevice> = Vec::new();
    let mut last_adb_status: Option<AdbStatus> = None;

    let emit_if_changed = |devs: Vec<ConnectedDevice>,
                           status: AdbStatus,
                           last_devs: &mut Vec<ConnectedDevice>,
                           last_status: &mut Option<AdbStatus>| {
        let status_changed = last_status.as_ref() != Some(&status);
        if devs != *last_devs || status_changed {
            *last_devs = devs.clone();
            *last_status = Some(status.clone());
            on_change(devs, status);
        }
    };

    loop {
        let (devs, status) = list_adb_devices_with_status().await;
        emit_if_changed(devs, status.clone(), &mut last_snapshot, &mut last_adb_status);

        if !status.available {
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }

        // Try persistent ADB host:track-devices socket (zero polling overhead)
        match TcpStream::connect("127.0.0.1:5037").await {
            Ok(mut stream) => {
                let req = b"0012host:track-devices";
                if stream.write_all(req).await.is_ok() {
                    let mut ok_buf = [0u8; 4];
                    if stream.read_exact(&mut ok_buf).await.is_ok() && &ok_buf == b"OKAY" {
                        let mut len_buf = [0u8; 4];
                        while stream.read_exact(&mut len_buf).await.is_ok() {
                            let len_str = String::from_utf8_lossy(&len_buf);
                            let payload_len = match usize::from_str_radix(&len_str, 16) {
                                Ok(n) if n <= 1024 * 1024 => n,
                                _ => break,
                            };
                            let mut payload = vec![0u8; payload_len];
                            if payload_len > 0 && stream.read_exact(&mut payload).await.is_err() {
                                break;
                            }
                            let (devs, st) = list_adb_devices_with_status().await;
                            emit_if_changed(devs, st, &mut last_snapshot, &mut last_adb_status);
                        }
                    }
                }
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(2000)).await;
            }
        }

        tokio::time::sleep(Duration::from_millis(1000)).await;
    }
}
