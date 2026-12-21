//! Batteries of connected peripherals: controllers through the kernel's
//! power-supply class, Logitech headsets through HID++ over hidraw.
//!
//! Everything here is read-only. Devices are queried one at a time, handles
//! are closed after each reading, and any failure just leaves that device out
//! of the snapshot; audio, input and Bluetooth profiles are never touched.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_channel::Sender;

use crate::event::{DeviceKind, Event, PeripheralBattery};

const POLL_INTERVAL: Duration = Duration::from_secs(5);
const REPLY_TIMEOUT_MS: i32 = 400;
const LOGITECH_VENDOR: u32 = 0x046d;

const HIDPP_SHORT: u8 = 0x10;
const HIDPP_LONG: u8 = 0x11;
const HIDPP_DEVICE: u8 = 0xff;
/// Kept out of the way of Solaar's software id (0x0B is also what it uses,
/// but HID++ replies are matched by feature, function and device anyway).
const SW_ID: u8 = 0x0b;

const FEATURE_BATTERY_STATUS: u16 = 0x1000;
const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;
const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
const FEATURE_ADC_MEASUREMENT: u16 = 0x1f20;

pub fn start(tx: Sender<Event>) {
    crate::util::spawn("risland-devices", move || {
        let mut last: Option<Vec<PeripheralBattery>> = None;
        loop {
            let snapshot = snapshot();
            if last.as_ref() != Some(&snapshot) {
                last = Some(snapshot.clone());
                if tx
                    .send_blocking(Event::PeripheralBatteries(snapshot))
                    .is_err()
                {
                    return;
                }
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    });
}

fn snapshot() -> Vec<PeripheralBattery> {
    let mut devices = controller_batteries();
    devices.extend(headset_batteries());
    devices.sort_by(|a, b| a.id.cmp(&b.id));
    devices
}

// ------------------------------------------------------------ controllers

/// Playstation controllers expose their charge under
/// `/sys/class/power_supply/ps-controller-battery-<mac>` only while connected.
fn controller_batteries() -> Vec<PeripheralBattery> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("ps-controller-battery-") {
            continue;
        }
        let Some(percent) = read_capacity(&entry.path().join("capacity")) else {
            continue;
        };
        out.push(PeripheralBattery {
            id: format!("controller:{name}"),
            kind: DeviceKind::Controller,
            battery: percent,
        });
    }
    out
}

fn read_capacity(path: &Path) -> Option<u8> {
    let text = fs::read_to_string(path).ok()?;
    parse_percent(&text)
}

fn parse_percent(text: &str) -> Option<u8> {
    text.trim().parse::<u8>().ok().filter(|p| *p <= 100)
}

// --------------------------------------------------------------- headsets

/// Logitech headsets on hidraw, with a stable id built from the HID device.
fn headset_batteries() -> Vec<PeripheralBattery> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hidraw") else {
        return out;
    };
    let mut nodes: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let node = entry.file_name();
        let Some(node) = node.to_str() else {
            continue;
        };
        let uevent = entry.path().join("device/uevent");
        let Ok(text) = fs::read_to_string(&uevent) else {
            continue;
        };
        let Some(info) = parse_hid_uevent(&text) else {
            continue;
        };
        if info.vendor != LOGITECH_VENDOR || !is_headset_name(&info.name) {
            continue;
        }
        let id = match info.phys {
            Some(phys) => format!("headset:{}:{phys}", info.id),
            None => format!("headset:{}:{node}", info.id),
        };
        nodes.push((id, PathBuf::from("/dev").join(node)));
    }
    nodes.sort_by(|a, b| a.0.cmp(&b.0));
    for (id, path) in nodes {
        if let Some(battery) = headset_battery(&path) {
            out.push(PeripheralBattery {
                id,
                kind: DeviceKind::Headset,
                battery,
            });
        }
    }
    out
}

struct HidInfo {
    id: String,
    vendor: u32,
    name: String,
    phys: Option<String>,
}

fn parse_hid_uevent(text: &str) -> Option<HidInfo> {
    let mut id = None;
    let mut name = None;
    let mut phys = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("HID_ID=") {
            id = Some(value.trim().to_owned());
        } else if let Some(value) = line.strip_prefix("HID_NAME=") {
            name = Some(value.trim().to_owned());
        } else if let Some(value) = line.strip_prefix("HID_PHYS=") {
            phys = Some(value.trim().to_owned());
        }
    }
    let id = id?;
    let name = name?;
    let mut parts = id.split(':');
    let _bus = parts.next()?;
    let vendor = u32::from_str_radix(parts.next()?, 16).ok()?;
    let _product = parts.next()?;
    Some(HidInfo {
        id,
        vendor,
        name,
        phys: phys.filter(|p| !p.is_empty()),
    })
}

fn is_headset_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["headset", "headphone", "earbud"]
        .iter()
        .any(|word| lower.contains(word))
}

fn headset_battery(path: &Path) -> Option<u8> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    let mut dev = Hidpp { file, long: true };
    dev.battery()
}

struct Hidpp {
    file: File,
    long: bool,
}

impl Hidpp {
    fn battery(&mut self) -> Option<u8> {
        for (feature, function, decode) in [
            (
                FEATURE_UNIFIED_BATTERY,
                0x10,
                decode_unified as fn(&[u8]) -> Option<u8>,
            ),
            (FEATURE_BATTERY_STATUS, 0x00, decode_battery_status),
            (FEATURE_BATTERY_VOLTAGE, 0x00, decode_battery_voltage),
            (FEATURE_ADC_MEASUREMENT, 0x00, decode_adc_measurement),
        ] {
            let Some(index) = self.feature_index(feature) else {
                continue;
            };
            let Some(reply) = self.call(index, function, &[]) else {
                continue;
            };
            if let Some(percent) = decode(&reply) {
                return Some(percent);
            }
        }
        None
    }

    /// Asks ROOT.GetFeature for a feature's index. Zero means absent.
    fn feature_index(&mut self, feature: u16) -> Option<u8> {
        let hi = (feature >> 8) as u8;
        let lo = feature as u8;
        let reply = self.call(0x00, 0x00, &[hi, lo])?;
        reply.first().copied().filter(|index| *index != 0)
    }

    /// Sends a feature request and waits for its matching reply.
    fn call(&mut self, feature: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
        let long = self.long;
        if let Some(reply) = self.send(feature, function, params, long) {
            return Some(reply);
        }
        if long {
            // Older direct devices only accept short reports.
            self.long = false;
            return self.send(feature, function, params, false);
        }
        None
    }

    fn send(&mut self, feature: u8, function: u8, params: &[u8], long: bool) -> Option<Vec<u8>> {
        let low = (function & 0xf0) | SW_ID;
        let mut payload = vec![feature, low];
        payload.extend_from_slice(params);
        let mut message = Vec::with_capacity(20);
        if long {
            message.push(HIDPP_LONG);
            message.push(HIDPP_DEVICE);
            message.extend_from_slice(&payload);
            message.resize(20, 0);
        } else {
            if payload.len() > 5 {
                return None;
            }
            message.push(HIDPP_SHORT);
            message.push(HIDPP_DEVICE);
            message.extend_from_slice(&payload);
            message.resize(7, 0);
        }
        self.drain();
        self.file.write_all(&message).ok()?;

        let deadline = Instant::now() + Duration::from_millis(REPLY_TIMEOUT_MS as u64);
        let mut buf = [0_u8; 64];
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let remaining = deadline
                .duration_since(now)
                .as_millis()
                .min(i32::MAX as u128) as i32;
            if !self.readable(remaining) {
                return None;
            }
            let len = self.file.read(&mut buf).ok()?;
            if len < 4 {
                continue;
            }
            let report = buf[0];
            if report != HIDPP_SHORT && report != HIDPP_LONG {
                continue;
            }
            let device = buf[1];
            if device != HIDPP_DEVICE && device != (HIDPP_DEVICE ^ 0xff) {
                continue;
            }
            let data = &buf[2..len];
            if data[0] == 0xff && data.get(1) == Some(&feature) && data.get(2) == Some(&low) {
                return None;
            }
            if data[0] == feature && data[1] == low {
                return Some(data[2..].to_vec());
            }
        }
    }

    fn drain(&mut self) {
        let mut buf = [0_u8; 64];
        while self.readable(0) {
            if self.file.read(&mut buf).is_err() {
                break;
            }
        }
    }

    fn readable(&self, timeout_ms: i32) -> bool {
        let mut pfd = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pfd` points to one valid pollfd and poll only writes to it.
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        ready > 0 && pfd.revents & libc::POLLIN != 0
    }
}

fn decode_unified(reply: &[u8]) -> Option<u8> {
    let discharge = *reply.first()?;
    if (1..=100).contains(&discharge) {
        return Some(discharge);
    }
    let level = *reply.get(1)?;
    Some(match level {
        8 => 90,
        4 => 50,
        2 => 20,
        1 => 5,
        _ => 0,
    })
}

fn decode_battery_status(reply: &[u8]) -> Option<u8> {
    let discharge = *reply.first()?;
    (1..=100).contains(&discharge).then_some(discharge)
}

fn decode_battery_voltage(reply: &[u8]) -> Option<u8> {
    let millivolt = u16::from_be_bytes([*reply.first()?, *reply.get(1)?]);
    if millivolt == 0 {
        return None;
    }
    Some(estimate_battery_level(millivolt))
}

fn decode_adc_measurement(reply: &[u8]) -> Option<u8> {
    let millivolt = u16::from_be_bytes([*reply.first()?, *reply.get(1)?]);
    let flags = *reply.get(2)?;
    // Bit 0 says the reading is valid; headsets that are connected but
    // inactive return an error or a reading without it.
    if millivolt == 0 || flags & 0x01 == 0 {
        return None;
    }
    Some(estimate_battery_level(millivolt))
}

/// Logitech's voltage-to-percent curve: linear between the points.
fn estimate_battery_level(millivolt: u16) -> u8 {
    const CURVE: [(i32, i32); 13] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3646, 5),
        (3579, 2),
        (3500, 0),
    ];
    let mv = i32::from(millivolt);
    if mv >= CURVE[0].0 {
        return 100;
    }
    if mv <= CURVE[CURVE.len() - 1].0 {
        return 0;
    }
    for pair in CURVE.windows(2) {
        let (v_high, p_high) = pair[0];
        let (v_low, p_low) = pair[1];
        if (v_low..=v_high).contains(&mv) {
            let percent = f64::from(p_low)
                + f64::from(p_high - p_low) * f64::from(mv - v_low) / f64::from(v_high - v_low);
            return percent.round().clamp(0.0, 100.0) as u8;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::{
        decode_adc_measurement, decode_battery_status, decode_battery_voltage, decode_unified,
        estimate_battery_level, is_headset_name, parse_hid_uevent, parse_percent,
    };

    #[test]
    fn estimates_voltage_like_the_curve() {
        assert_eq!(estimate_battery_level(4200), 100, "above the top");
        assert_eq!(estimate_battery_level(3000), 0, "below the bottom");
        assert_eq!(estimate_battery_level(3811), 50, "on a point");
        assert_eq!(estimate_battery_level(3801), 47, "between 50 and 40");
        assert_eq!(estimate_battery_level(3798), 46, "between 50 and 40");
    }

    #[test]
    fn decodes_battery_feature_replies() {
        assert_eq!(decode_unified(&[65, 4, 0]), Some(65), "percentage first");
        assert_eq!(decode_unified(&[0, 4, 0]), Some(50), "approximate level");
        assert_eq!(
            decode_battery_status(&[80, 70, 0]),
            Some(80),
            "battery status"
        );
        assert_eq!(decode_battery_status(&[0, 0, 0]), None, "unknown status");
        assert_eq!(
            decode_battery_voltage(&[0x0e, 0xd6, 0x01]),
            Some(46),
            "battery voltage"
        );
        assert_eq!(
            decode_adc_measurement(&[0x0e, 0xd6, 0x01]),
            Some(46),
            "adc measurement"
        );
        assert_eq!(
            decode_adc_measurement(&[0x0e, 0xd6, 0x00]),
            None,
            "inactive reading"
        );
        assert_eq!(decode_adc_measurement(&[0, 0, 1]), None, "zero voltage");
    }

    #[test]
    fn parses_sysfs_and_hid_names() {
        assert_eq!(parse_percent("45\n"), Some(45), "capacity");
        assert_eq!(parse_percent("101"), None, "out of range");
        assert_eq!(parse_percent("x"), None, "garbage");
        assert!(is_headset_name("Logitech PRO X Wireless Gaming Headset"));
        assert!(is_headset_name("WH-1000XM5 Headphones"));
        assert!(is_headset_name("Wireless Earbuds"));
        assert!(!is_headset_name("G Pro Wireless Gaming Mouse"));
        let info = parse_hid_uevent(
            "HID_ID=0003:0000046D:00000ABA\n\
             HID_NAME=Logitech PRO X Wireless Gaming Headset\n\
             HID_PHYS=usb-0000:0a:00.3-3/input3\n",
        )
        .expect("uevent parses");
        assert_eq!(info.vendor, 0x046d, "vendor");
        assert_eq!(info.name, "Logitech PRO X Wireless Gaming Headset");
        assert_eq!(info.phys.as_deref(), Some("usb-0000:0a:00.3-3/input3"));
    }
}
