//! The countdown timer and the durations used most recently.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How many recently used durations are remembered.
pub const RECENTS: usize = 5;

/// A countdown, running or paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    /// The duration it was started with.
    pub total: Duration,
    pub run: Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Running { end: Instant },
    Paused { left: Duration },
}

impl Timer {
    pub fn start(total: Duration, now: Instant) -> Self {
        Self {
            total,
            run: Run::Running { end: now + total },
        }
    }

    /// Time left; zero once it has run out.
    pub fn left(&self, now: Instant) -> Duration {
        match self.run {
            Run::Running { end } => end.saturating_duration_since(now),
            Run::Paused { left } => left,
        }
    }

    pub fn paused(&self) -> bool {
        matches!(self.run, Run::Paused { .. })
    }

    /// Whether it ran out. A paused timer never does.
    pub fn done(&self, now: Instant) -> bool {
        matches!(self.run, Run::Running { end } if end <= now)
    }

    pub fn pause(self, now: Instant) -> Self {
        Self {
            run: Run::Paused {
                left: self.left(now),
            },
            ..self
        }
    }

    pub fn resume(self, now: Instant) -> Self {
        Self {
            run: Run::Running {
                end: now + self.left(now),
            },
            ..self
        }
    }
}

/// Puts `total` first in `recents`, dropping a repeat and the oldest past
/// [`RECENTS`].
pub fn remember(recents: &mut Vec<Duration>, total: Duration) {
    recents.retain(|d| *d != total);
    recents.insert(0, total);
    recents.truncate(RECENTS);
}

/// `25 min`, `1 h`, `1 h 30 min`.
pub fn describe(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    match (mins / 60, mins % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `$XDG_STATE_HOME/risland/timers`: one duration in seconds per line.
fn recents_path() -> PathBuf {
    crate::util::state_dir().join("risland").join("timers")
}

pub fn load_recents() -> Vec<Duration> {
    let Ok(text) = fs::read_to_string(recents_path()) else {
        return Vec::new();
    };
    parse_recents(&text)
}

fn parse_recents(text: &str) -> Vec<Duration> {
    let mut recents: Vec<Duration> = Vec::new();
    for secs in text.lines().filter_map(|l| l.trim().parse::<u64>().ok()) {
        let d = Duration::from_secs(secs);
        if secs > 0 && !recents.contains(&d) && recents.len() < RECENTS {
            recents.push(d);
        }
    }
    recents
}

pub fn save_recents(recents: &[Duration]) {
    let path = recents_path();
    let text: String = recents
        .iter()
        .map(|d| format!("{}\n", d.as_secs()))
        .collect();
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, text));
    if let Err(e) = written {
        eprintln!("risland: cannot save {}: {e}", path.display());
    }
}

/// Plays the freedesktop "alarm-clock-elapsed" sound, if anything can.
pub fn play_sound() {
    use std::process::{Command, Stdio};
    const FILE: &str = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";
    let mut command = if crate::util::find_program("canberra-gtk-play").is_some() {
        let mut c = Command::new("canberra-gtk-play");
        c.args(["-i", "alarm-clock-elapsed", "-d", "risland timer"]);
        c
    } else if std::path::Path::new(FILE).is_file() {
        let Some(player) = ["pw-play", "paplay"]
            .into_iter()
            .find(|p| crate::util::find_program(p).is_some())
        else {
            return;
        };
        let mut c = Command::new(player);
        c.arg(FILE);
        c
    } else {
        return;
    };
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    // Reap it once it exits, so no zombie stays behind.
    if let Ok(mut child) = child {
        crate::util::spawn("timer sound", move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{RECENTS, Timer, describe, parse_recents, remember};

    #[test]
    fn counts_down_and_pauses() {
        let t0 = Instant::now();
        let min = Duration::from_secs(60);
        let timer = Timer::start(5 * min, t0);
        assert_eq!(timer.left(t0 + min), 4 * min, "running");
        assert!(!timer.done(t0 + min), "not yet done");
        assert!(timer.done(t0 + 5 * min), "done at the end");
        assert_eq!(timer.left(t0 + 9 * min), Duration::ZERO, "never negative");

        let paused = timer.pause(t0 + min);
        assert!(paused.paused(), "paused");
        assert_eq!(
            paused.left(t0 + 9 * min),
            4 * min,
            "paused time stands still"
        );
        assert!(!paused.done(t0 + 9 * min), "a paused timer never runs out");

        let resumed = paused.resume(t0 + 10 * min);
        assert_eq!(
            resumed.left(t0 + 11 * min),
            3 * min,
            "resumes where it paused"
        );
    }

    #[test]
    fn remembers_recent_durations() {
        let mins = |m: u64| Duration::from_secs(m * 60);
        let mut recents = Vec::new();
        for m in [1, 2, 3, 4, 5, 6] {
            remember(&mut recents, mins(m));
        }
        assert_eq!(recents.len(), RECENTS, "capped");
        assert_eq!(recents[0], mins(6), "newest first");
        remember(&mut recents, mins(4));
        assert_eq!(
            recents,
            vec![mins(4), mins(6), mins(5), mins(3), mins(2)],
            "a repeat moves to the front"
        );
    }

    #[test]
    fn parses_saved_recents() {
        let recents = parse_recents("300\n\nnope\n0\n300\n1500\n");
        assert_eq!(
            recents,
            vec![Duration::from_secs(300), Duration::from_secs(1500)],
            "skips junk, zero and repeats"
        );
    }

    #[test]
    fn describes_durations() {
        assert_eq!(describe(Duration::from_secs(25 * 60)), "25 min", "minutes");
        assert_eq!(describe(Duration::from_secs(3600)), "1 h", "hour");
        assert_eq!(describe(Duration::from_secs(5400)), "1 h 30 min", "both");
    }
}
