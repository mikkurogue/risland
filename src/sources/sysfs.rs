//! Backlight brightness and battery state, polled from sysfs on background
//! threads. The reads are a few bytes from kernel attributes, so polling is cheap.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use async_channel::Sender;

use crate::event::{Event, PowerNotice};

const BACKLIGHT_INTERVAL: Duration = Duration::from_millis(200);
const BATTERY_INTERVAL: Duration = Duration::from_secs(2);

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse().ok()
}

fn sorted_entries(dir: &str) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    entries.sort();
    entries
}

// ---------------------------------------------------------- backlight

pub fn start_backlight(tx: Sender<Event>) {
    let entries = sorted_entries("/sys/class/backlight");
    // Firmware (`acpi_video*`) interfaces are the least reliable; prefer the rest.
    let Some(dir) = entries
        .iter()
        .find(|p| !p.to_string_lossy().contains("acpi_video"))
        .or_else(|| entries.first())
        .cloned()
    else {
        return;
    };
    let Some(max) = read_u64(&dir.join("max_brightness")).filter(|&m| m > 0) else {
        return;
    };
    let path = dir.join("brightness");
    let percent = move || read_u64(&path).map(|b| (b.min(max) * 100 / max) as u32);
    crate::util::spawn("risland-backlight", move || {
        let mut last = percent();
        loop {
            thread::sleep(BACKLIGHT_INTERVAL);
            let now = percent();
            if now.is_some() && now != last {
                last = now;
                if let Some(percent) = now
                    && tx.send_blocking(Event::Brightness { percent }).is_err()
                {
                    return;
                }
            }
        }
    });
}

// ------------------------------------------------------------ battery

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PowerState {
    percent: u8,
    charging: bool,
}

/// The notice, if any, for going from `prev` to `now`.
fn power_notice(prev: PowerState, now: PowerState, low_levels: &[u8]) -> Option<PowerNotice> {
    if now.charging && !prev.charging {
        return Some(PowerNotice::Charging);
    }
    let crossed_low = low_levels
        .iter()
        .any(|&level| prev.percent > level && now.percent <= level);
    (!now.charging && crossed_low).then_some(PowerNotice::Low)
}

struct Supplies {
    batteries: Vec<PathBuf>,
    mains: Vec<PathBuf>,
}

impl Supplies {
    fn find() -> Self {
        let mut batteries = Vec::new();
        let mut mains = Vec::new();
        for dir in sorted_entries("/sys/class/power_supply") {
            match read_trimmed(&dir.join("type")).as_deref() {
                // `scope = Device` marks peripherals such as a mouse's battery.
                Some("Battery")
                    if read_trimmed(&dir.join("scope")).as_deref() != Some("Device") =>
                {
                    batteries.push(dir);
                }
                Some("Mains") => mains.push(dir),
                _ => {}
            }
        }
        Self { batteries, mains }
    }

    fn read(&self) -> Option<PowerState> {
        // Several batteries combine by energy, as on ThinkPads with two packs.
        let mut now = 0_u64;
        let mut full = 0_u64;
        let mut capacity_sum = 0_u64;
        let mut statuses = Vec::new();
        for dir in &self.batteries {
            let capacity = read_u64(&dir.join("capacity"));
            let pair = [("energy_now", "energy_full"), ("charge_now", "charge_full")]
                .iter()
                .find_map(|(n, f)| Some((read_u64(&dir.join(n))?, read_u64(&dir.join(f))?)));
            match (pair, capacity) {
                (Some((n, f)), _) if f > 0 => {
                    now += n.min(f);
                    full += f;
                }
                (_, Some(c)) => capacity_sum += c.min(100),
                _ => continue,
            }
            statuses.push(read_trimmed(&dir.join("status")).unwrap_or_default());
        }
        if statuses.is_empty() {
            return None;
        }
        let percent = (now * 100)
            .checked_div(full)
            .unwrap_or(capacity_sum / statuses.len() as u64);
        let plugged = if self.mains.is_empty() {
            statuses.iter().any(|s| s == "Charging" || s == "Full")
        } else {
            self.mains
                .iter()
                .any(|d| read_u64(&d.join("online")) == Some(1))
        };
        Some(PowerState {
            percent: u8::try_from(percent.min(100)).unwrap_or(100),
            charging: plugged,
        })
    }
}

/// `low_levels` can change while it runs, when the config is reloaded.
pub fn start_battery(tx: Sender<Event>, low_levels: Arc<Mutex<Vec<u8>>>) {
    let supplies = Supplies::find();
    if supplies.batteries.is_empty() {
        return;
    }
    let Some(mut last) = supplies.read() else {
        return;
    };
    let send = |tx: &Sender<Event>, state: PowerState, notice| {
        tx.send_blocking(Event::Battery {
            percent: state.percent,
            charging: state.charging,
            notice,
        })
        .is_ok()
    };
    crate::util::spawn("risland-battery", move || {
        if !send(&tx, last, None) {
            return;
        }
        loop {
            thread::sleep(BATTERY_INTERVAL);
            let Some(now) = supplies.read() else { continue };
            if now != last {
                let levels = low_levels
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                let notice = power_notice(last, now, &levels);
                last = now;
                if !send(&tx, now, notice) {
                    return;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{PowerState, power_notice};
    use crate::event::PowerNotice;

    const LOW: [u8; 2] = [20, 10];

    fn st(percent: u8, charging: bool) -> PowerState {
        PowerState { percent, charging }
    }

    #[test]
    fn plugging_in_announces_charging() {
        assert_eq!(
            power_notice(st(50, false), st(50, true), &LOW),
            Some(PowerNotice::Charging),
            "plug"
        );
        assert_eq!(
            power_notice(st(50, true), st(51, true), &LOW),
            None,
            "still charging"
        );
    }

    #[test]
    fn crossing_a_low_level_warns_once() {
        assert_eq!(
            power_notice(st(21, false), st(20, false), &LOW),
            Some(PowerNotice::Low),
            "cross 20"
        );
        assert_eq!(
            power_notice(st(20, false), st(19, false), &LOW),
            None,
            "below 20 already"
        );
        assert_eq!(
            power_notice(st(11, false), st(9, false), &LOW),
            Some(PowerNotice::Low),
            "cross 10"
        );
        assert_eq!(
            power_notice(st(21, true), st(20, true), &LOW),
            None,
            "charging"
        );
    }
}
