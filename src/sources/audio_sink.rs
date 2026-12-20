//! Available audio sinks and the default one, through `wpctl` (PipeWire) or
//! `pactl`, so the expanded island can offer a choice of output.
//!
//! `pactl subscribe` tells us when a sink changes; the list is then read again
//! and reported only if it differs. Without `pactl`/`stdbuf` it polls instead,
//! like the volume watcher in `audio`.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use async_channel::Sender;

use crate::event::{AudioSink, Event};
use crate::sources::audio::Backend;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const RESTART_DELAY: Duration = Duration::from_secs(2);

type SinkList = (Vec<AudioSink>, Option<String>);

/// The program and arguments that make `sink` the default output.
pub fn set_default_command(backend: Backend, sink: &AudioSink) -> (&'static str, Vec<String>) {
    match backend {
        Backend::Wpctl => ("wpctl", vec!["set-default".into(), sink.id.clone()]),
        Backend::Pactl => ("pactl", vec!["set-default-sink".into(), sink.name.clone()]),
    }
}

/// Makes `sink` the default output without waiting for the command to finish.
pub fn set_default(backend: Backend, sink: &AudioSink) {
    let (program, args) = set_default_command(backend, sink);
    crate::util::spawn("risland-sink-switcher", move || {
        if let Err(e) = Command::new(program)
            .args(&args)
            .stdout(Stdio::null())
            .status()
        {
            eprintln!("risland: {program}: {e}");
        }
    });
}

pub fn start(backend: Backend, tx: Sender<Event>) {
    crate::util::spawn("risland-audio-sink", move || watch(backend, &tx));
}

fn watch(backend: Backend, tx: &Sender<Event>) {
    let mut last: Option<SinkList> = None;
    if !report(backend, &mut last, tx) {
        return;
    }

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
                    if !report(backend, &mut last, tx) {
                        return;
                    }
                }
            }
        };
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if (line.contains("on sink #") || line.contains("on server"))
                    && !report(backend, &mut last, tx)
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
        // The sinks may have changed while we were not watching.
        if !report(backend, &mut last, tx) {
            return;
        }
    }
}

/// Reads the sinks and reports them if they differ from `last`.
/// Returns false when the channel is closed.
fn report(backend: Backend, last: &mut Option<SinkList>, tx: &Sender<Event>) -> bool {
    let now = list_sinks(backend);
    if now.is_some() && last.as_ref() != now.as_ref() {
        *last = now.clone();
        if let Some((mut sinks, default)) = now {
            // `wpctl list` only gives node names; the friendly descriptions
            // are looked up here, so they are fetched once per change and
            // not on every poll that finds the list unchanged.
            if backend == Backend::Wpctl {
                for sink in &mut sinks {
                    if let Some(description) = wpctl_description(&sink.id) {
                        sink.description = description;
                    }
                }
            }
            return tx
                .send_blocking(Event::AudioSinks { sinks, default })
                .is_ok();
        }
    }
    true
}

fn list_sinks(backend: Backend) -> Option<SinkList> {
    match backend {
        Backend::Wpctl => {
            let out = run("wpctl", &["list", "audio", "sinks"])?;
            let mut sinks: Vec<AudioSink> = Vec::new();
            let mut default = None;
            for (sink, is_default) in parse_wpctl_list(&out) {
                if is_default {
                    default = Some(sink.name.clone());
                }
                sinks.push(sink);
            }
            Some((sinks, default))
        }
        Backend::Pactl => {
            let out = run("pactl", &["list", "sinks"])?;
            let default = run("pactl", &["get-default-sink"])
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            Some((parse_pactl_sinks(&out), default))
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

/// `wpctl list audio sinks` lines are tab-separated:
/// `47<TAB>alsa_output.…<TAB>audio/sink<TAB>*`, the `*` marking the default.
/// The description starts out as the node name; `list_sinks` replaces it.
fn parse_wpctl_list(out: &str) -> Vec<(AudioSink, bool)> {
    let mut sinks = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 || parts[2].trim() != "audio/sink" {
            continue;
        }
        let name = parts[1].trim().to_owned();
        let is_default = parts.get(3).is_some_and(|p| p.trim() == "*");
        sinks.push((
            AudioSink {
                id: parts[0].trim().to_owned(),
                description: name.clone(),
                name,
            },
            is_default,
        ));
    }
    sinks
}

/// The `node.description` (or `node.nick`) from `wpctl inspect <id>`.
fn wpctl_description(id: &str) -> Option<String> {
    let out = run("wpctl", &["inspect", id])?;
    parse_wpctl_inspect(&out)
}

fn parse_wpctl_inspect(out: &str) -> Option<String> {
    let mut nick = None;
    for line in out.lines() {
        let line = line.trim();
        if let Some(value) = line
            .strip_prefix("node.description = ")
            .or_else(|| line.strip_prefix("* node.description = "))
        {
            return Some(value.trim().trim_matches('"').to_owned());
        }
        if let Some(value) = line
            .strip_prefix("node.nick = ")
            .or_else(|| line.strip_prefix("* node.nick = "))
        {
            nick = Some(value.trim().trim_matches('"').to_owned());
        }
    }
    nick
}

/// `pactl list sinks` blocks, each starting with `Sink #<index>` and carrying
/// `Name:` and `Description:` lines.
fn parse_pactl_sinks(out: &str) -> Vec<AudioSink> {
    let mut sinks = Vec::new();
    let mut current: Option<AudioSink> = None;
    for line in out.lines() {
        let line = line.trim();
        if let Some(index) = line.strip_prefix("Sink #") {
            if let Some(sink) = current.take() {
                sinks.push(sink);
            }
            current = Some(AudioSink {
                id: index.trim().to_owned(),
                name: String::new(),
                description: String::new(),
            });
        } else if let Some(sink) = &mut current {
            if let Some(name) = line.strip_prefix("Name:") {
                sink.name = name.trim().to_owned();
            } else if let Some(description) = line.strip_prefix("Description:") {
                sink.description = description.trim().to_owned();
            }
        }
    }
    if let Some(sink) = current {
        sinks.push(sink);
    }
    sinks
        .into_iter()
        .filter(|s| !s.name.is_empty())
        .map(|mut s| {
            if s.description.is_empty() {
                s.description.clone_from(&s.name);
            }
            s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{parse_pactl_sinks, parse_wpctl_inspect, parse_wpctl_list, set_default_command};
    use crate::event::AudioSink;
    use crate::sources::audio::Backend;

    fn sink(id: &str, name: &str) -> AudioSink {
        AudioSink {
            id: id.to_owned(),
            name: name.to_owned(),
            description: name.to_owned(),
        }
    }

    #[test]
    fn parses_wpctl_list() {
        let out = "47\tala_output.usb-Logitech-00.analog-stereo\taudio/sink\t*\n\
                   49\tala_output.usb-Maono-00.analog-stereo\taudio/sink\t\n\
                   50\tsome-video-node\tvideo/sink\t*\n";
        let parsed = parse_wpctl_list(out);
        assert_eq!(parsed.len(), 2, "only audio sinks");
        assert_eq!(parsed[0].0.id, "47", "first id");
        assert!(parsed[0].1, "first is the default");
        assert!(!parsed[1].1, "second is not the default");
    }

    #[test]
    fn parses_wpctl_descriptions() {
        let out = "  * node.description = \"PRO X Wireless Gaming Headset Analog Stereo\"\n\
                   \t* node.nick = \"PRO X Wireless Gaming Headset\"\n";
        assert_eq!(
            parse_wpctl_inspect(out),
            Some("PRO X Wireless Gaming Headset Analog Stereo".to_owned()),
            "description wins over nick"
        );
        assert_eq!(
            parse_wpctl_inspect("  * node.nick = \"Headset\"\n"),
            Some("Headset".to_owned()),
            "nick is the fallback"
        );
        assert_eq!(parse_wpctl_inspect("nothing"), None, "no description");
    }

    #[test]
    fn parses_pactl_sinks() {
        let out = "Sink #71\n\tState: RUNNING\n\tName: alsa_output.usb-Logitech-00.analog-stereo\n\tDescription: PRO X Wireless Gaming Headset Analog Stereo\n\
                   Sink #65\n\tName: alsa_output.pci-0000_09_00.1.hdmi-stereo\n\tDescription: GA104 HDMI\n";
        let parsed = parse_pactl_sinks(out);
        assert_eq!(parsed.len(), 2, "two blocks");
        assert_eq!(parsed[0].id, "71", "first index");
        assert_eq!(
            parsed[0].description, "PRO X Wireless Gaming Headset Analog Stereo",
            "description kept"
        );
        assert_eq!(
            parsed[1].name, "alsa_output.pci-0000_09_00.1.hdmi-stereo",
            "second name"
        );
    }

    #[test]
    fn set_default_commands() {
        let out = sink("47", "alsa_output.usb-Logitech-00.analog-stereo");
        assert_eq!(
            set_default_command(Backend::Wpctl, &out),
            ("wpctl", vec!["set-default".to_owned(), "47".to_owned()]),
            "wpctl switches by id"
        );
        assert_eq!(
            set_default_command(Backend::Pactl, &out),
            (
                "pactl",
                vec![
                    "set-default-sink".to_owned(),
                    "alsa_output.usb-Logitech-00.analog-stereo".to_owned()
                ]
            ),
            "pactl switches by name"
        );
    }
}
