//! Output volume of the default sink, through `wpctl` (PipeWire) or `pactl`.
//!
//! `pactl subscribe` tells us when a sink changes; the volume is then read
//! again and reported only if it differs, so stream churn stays silent.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use async_channel::Sender;

use crate::event::Event;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const RESTART_DELAY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Wpctl,
    Pactl,
}

impl Backend {
    pub fn detect() -> Option<Self> {
        if crate::util::find_program("wpctl").is_some() {
            Some(Self::Wpctl)
        } else if crate::util::find_program("pactl").is_some() {
            Some(Self::Pactl)
        } else {
            None
        }
    }

    /// The program and arguments that change the volume by `steps` 5 % steps.
    pub fn adjust_command(self, steps: i32) -> (&'static str, Vec<String>) {
        let amount = steps.unsigned_abs() * 5;
        let sign = if steps > 0 { '+' } else { '-' };
        match self {
            Self::Wpctl => (
                "wpctl",
                vec![
                    "set-volume".into(),
                    "-l".into(),
                    "1.0".into(),
                    "@DEFAULT_AUDIO_SINK@".into(),
                    format!("{amount}%{sign}"),
                ],
            ),
            Self::Pactl => (
                "pactl",
                vec![
                    "set-sink-volume".into(),
                    "@DEFAULT_SINK@".into(),
                    format!("{sign}{amount}%"),
                ],
            ),
        }
    }

    /// Changes the volume without waiting for the command to finish.
    pub fn adjust(self, steps: i32) {
        let (program, args) = self.adjust_command(steps);
        crate::util::spawn("risland-volume", move || {
            if let Err(e) = Command::new(program)
                .args(&args)
                .stdout(Stdio::null())
                .status()
            {
                eprintln!("risland: {program}: {e}");
            }
        });
    }

    fn read(self) -> Option<(u32, bool)> {
        match self {
            Self::Wpctl => parse_wpctl(&run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?),
            Self::Pactl => {
                let volume =
                    parse_pactl_volume(&run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?)?;
                let muted = run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
                    .is_some_and(|out| out.contains("yes"));
                Some((volume, muted))
            }
        }
    }
}

pub fn start(backend: Backend, tx: Sender<Event>) {
    crate::util::spawn("risland-audio", move || watch(backend, &tx));
}

fn watch(backend: Backend, tx: &Sender<Event>) {
    let mut last = backend.read();
    let report = |last: &mut Option<(u32, bool)>| -> bool {
        let now = backend.read();
        if now.is_some() && now != *last {
            *last = now;
            if let Some((percent, muted)) = now {
                return tx.send_blocking(Event::Volume { percent, muted }).is_ok();
            }
        }
        true
    };

    // pactl block-buffers its output into a pipe, so events would arrive only
    // when the buffer fills. stdbuf makes it flush every line.
    let can_subscribe = crate::util::find_program("pactl").is_some()
        && crate::util::find_program("stdbuf").is_some();
    loop {
        let child = if can_subscribe {
            Command::new("stdbuf")
                .args(["-oL", "pactl", "subscribe"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        };
        let mut child = match child {
            Ok(child) => child,
            Err(_) => {
                // Nothing to subscribe with: fall back to polling.
                loop {
                    std::thread::sleep(POLL_INTERVAL);
                    if !report(&mut last) {
                        return;
                    }
                }
            }
        };
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if (line.contains("on sink #") || line.contains("on server")) && !report(&mut last)
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        std::thread::sleep(RESTART_DELAY);
        // The default sink may have changed while we were not watching.
        if !report(&mut last) {
            return;
        }
    }
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `Volume: 0.45` or `Volume: 0.45 [MUTED]`.
fn parse_wpctl(out: &str) -> Option<(u32, bool)> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let number = rest.split_whitespace().next()?;
    let volume: f64 = number.parse().ok()?;
    Some((
        (volume * 100.0).round().max(0.0) as u32,
        rest.contains("[MUTED]"),
    ))
}

/// `Volume: front-left: 29491 /  45% / -20.81 dB,   front-right: ...`; the first channel wins.
fn parse_pactl_volume(out: &str) -> Option<u32> {
    out.split('/')
        .map(str::trim)
        .find_map(|part| part.strip_suffix('%')?.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::{Backend, parse_pactl_volume, parse_wpctl};

    #[test]
    fn parses_wpctl() {
        assert_eq!(parse_wpctl("Volume: 0.45\n"), Some((45, false)), "plain");
        assert_eq!(
            parse_wpctl("Volume: 1.20 [MUTED]\n"),
            Some((120, true)),
            "muted, boosted"
        );
        assert_eq!(parse_wpctl("garbage"), None, "garbage");
    }

    #[test]
    fn parses_pactl() {
        let out = "Volume: front-left: 29491 /  45% / -20.81 dB,   front-right: 29491 /  45% / -20.81 dB\n        balance 0.00\n";
        assert_eq!(parse_pactl_volume(out), Some(45), "stereo");
        assert_eq!(parse_pactl_volume("nothing"), None, "garbage");
    }

    #[test]
    fn adjust_commands() {
        assert_eq!(
            Backend::Wpctl.adjust_command(1),
            (
                "wpctl",
                vec![
                    "set-volume".to_owned(),
                    "-l".to_owned(),
                    "1.0".to_owned(),
                    "@DEFAULT_AUDIO_SINK@".to_owned(),
                    "5%+".to_owned()
                ]
            ),
            "wpctl up"
        );
        assert_eq!(
            Backend::Pactl.adjust_command(-2),
            (
                "pactl",
                vec![
                    "set-sink-volume".to_owned(),
                    "@DEFAULT_SINK@".to_owned(),
                    "-10%".to_owned()
                ]
            ),
            "pactl down"
        );
    }
}
