use crate::usb::link::{detect_adb_usb_speeds, resolve_adb_binary, ConnectedDevice, UsbSpeedTier};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub async fn list_adb_devices() -> Vec<ConnectedDevice> {
    let adb = resolve_adb_binary();
    let output = match Command::new(&adb)
        .args(["devices", "-l"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let usb_speeds = detect_adb_usb_speeds();
    let mut devices = Vec::new();

    for line in text.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let serial = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };
        let state = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        if state != "device" {
            continue;
        }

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
            .or_else(|| usb_speeds.first().map(|(_, tier)| tier.clone()))
            .unwrap_or(UsbSpeedTier::Unknown);

        let link_label = match speed {
            UsbSpeedTier::Usb3Gen2 => "USB 3.2 Gen 2 (10 Gbps) · Max Speed".to_string(),
            UsbSpeedTier::Usb3Gen1 => "USB 3.2 Gen 1 (5 Gbps) · High Speed".to_string(),
            UsbSpeedTier::Usb2 => {
                "USB 2.0 (480 Mbps) — capped at ~38 MB/s; switch to a USB 3.2 data cable"
                    .to_string()
            }
            UsbSpeedTier::Unknown => "USB Connected".to_string(),
        };

        devices.push(ConnectedDevice {
            serial,
            model,
            speed,
            link_label,
        });
    }

    devices
}

pub async fn run_hotplug_watcher<F>(on_change: F)
where
    F: Fn(Vec<ConnectedDevice>) + Send + Sync + 'static,
{
    let mut last_serials: Vec<String> = Vec::new();
    loop {
        let devs = list_adb_devices().await;
        let current_serials: Vec<String> = devs.iter().map(|d| d.serial.clone()).collect();
        if current_serials != last_serials {
            last_serials = current_serials;
            on_change(devs);
        }
        tokio::time::sleep(Duration::from_millis(1200)).await;
    }
}
