//! Which apps use the microphone, a camera or a screen share.
//!
//! Two watchers feed one state:
//!
//! - PipeWire, through `pw-dump --monitor`: recording streams linked to a
//!   microphone, and video sources in use. A video source backed by a device
//!   (V4L2 or libcamera) is a camera; any other one is a screen cast, such as
//!   the ones xdg-desktop-portal-hyprland and niri create.
//! - `/dev/video*` directly, for apps that open cameras themselves instead of
//!   going through PipeWire (most browsers and video-call apps). inotify says
//!   when a device is opened or closed; `/proc/*/fd` then says by whom.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_channel::Sender;
use serde::Deserialize;
use serde_json::Value;

use crate::event::{Event, Privacy};

const RESTART_DELAY: Duration = Duration::from_secs(3);
/// Opens come in bursts while an app probes a camera; let it settle.
const V4L2_SETTLE: Duration = Duration::from_millis(250);
/// Processes whose camera use PipeWire already reports.
const PIPEWIRE_PROCESSES: [&str; 2] = ["pipewire", "wireplumber"];

pub fn start(tx: Sender<Event>) {
    let shared = Arc::new(Mutex::new(Shared {
        tx,
        pipewire: Privacy::default(),
        v4l2: Vec::new(),
        sent: None,
    }));
    if crate::util::find_program("pw-dump").is_some() {
        let shared = Arc::clone(&shared);
        crate::util::spawn("risland-privacy-pw", move || watch_pipewire(&shared));
    } else {
        eprintln!("risland: pw-dump not found; microphone and screen share use is not shown");
    }
    crate::util::spawn("risland-privacy-v4l2", move || watch_v4l2(&shared));
}

/// What each watcher found, and what the island was last told.
struct Shared {
    tx: Sender<Event>,
    pipewire: Privacy,
    /// Apps holding a `/dev/video*` device open.
    v4l2: Vec<String>,
    sent: Option<Privacy>,
}

impl Shared {
    /// Tells the island if the combined state changed. False once the island
    /// is gone.
    fn report(&mut self) -> bool {
        let mut now = self.pipewire.clone();
        now.camera.extend(self.v4l2.iter().cloned());
        now.camera.sort();
        now.camera.dedup();
        if self.sent.as_ref() == Some(&now) {
            return true;
        }
        self.sent = Some(now.clone());
        self.tx.send_blocking(Event::Privacy(now)).is_ok()
    }
}

fn update(shared: &Mutex<Shared>, f: impl FnOnce(&mut Shared)) -> bool {
    let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
    f(&mut shared);
    shared.report()
}

// ------------------------------------------------------------ pipewire

/// One object in `pw-dump` output. `info` is null once it is removed.
#[derive(Deserialize)]
struct PwObject {
    id: u32,
    #[serde(rename = "type")]
    kind: String,
    info: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Node {
        class: String,
        running: bool,
        name: String,
        /// Set for nodes backed by hardware, such as a camera.
        device: bool,
    },
    Link {
        output: u32,
        input: u32,
    },
}

fn item(object: &PwObject) -> Option<Item> {
    let info = object.info.as_ref()?;
    let str_of = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    if object.kind.ends_with(":Node") {
        let props = info.get("props")?;
        let name = [
            "application.name",
            "application.process.binary",
            "node.description",
            "node.name",
        ]
        .iter()
        .find_map(|key| str_of(props, key))
        .unwrap_or_default();
        Some(Item::Node {
            class: str_of(props, "media.class").unwrap_or_default(),
            running: info.get("state").and_then(Value::as_str) == Some("running"),
            name,
            device: props.get("device.api").is_some(),
        })
    } else if object.kind.ends_with(":Link") {
        let id = |key: &str| info.get(key).and_then(Value::as_u64).map(|v| v as u32);
        Some(Item::Link {
            output: id("output-node-id")?,
            input: id("input-node-id")?,
        })
    } else {
        None
    }
}

/// Who records from a microphone, uses a camera or shares a screen.
fn privacy_of(items: &HashMap<u32, Item>) -> Privacy {
    let node = |id: u32| match items.get(&id) {
        Some(Item::Node {
            class,
            running,
            name,
            device,
        }) => Some((class.as_str(), *running, name.as_str(), *device)),
        _ => None,
    };
    let links = || {
        items.values().filter_map(|i| match i {
            Item::Link { output, input } => Some((*output, *input)),
            Item::Node { .. } => None,
        })
    };
    let mut privacy = Privacy::default();
    for (&id, item) in items {
        let Item::Node {
            class,
            running: true,
            name,
            device,
        } = item
        else {
            continue;
        };
        match class.as_str() {
            // A recording stream fed by a microphone, not by a sink monitor.
            "Stream/Input/Audio" => {
                let from_mic = links().any(|(out, inp)| {
                    inp == id && node(out).is_some_and(|(c, ..)| c.starts_with("Audio/Source"))
                });
                if from_mic {
                    privacy.mic.push(name.clone());
                }
            }
            "Video/Source" => {
                let mut users: Vec<String> = links()
                    .filter(|&(out, _)| out == id)
                    .filter_map(|(_, inp)| node(inp))
                    .filter(|(c, ..)| c.starts_with("Stream/Input/Video"))
                    .map(|(_, _, n, _)| n.to_owned())
                    .collect();
                if users.is_empty() {
                    // In use, but by something that is not a stream.
                    users.push(String::new());
                }
                if *device {
                    privacy.camera.extend(users);
                } else {
                    privacy.screen.extend(users);
                }
            }
            _ => {}
        }
    }
    for list in [&mut privacy.mic, &mut privacy.camera, &mut privacy.screen] {
        list.sort();
        list.dedup();
        // A name says more than "something": drop the blank once one is known.
        if list.len() > 1 {
            list.retain(|n| !n.is_empty());
        }
    }
    privacy
}

fn watch_pipewire(shared: &Mutex<Shared>) {
    loop {
        let child = Command::new("pw-dump")
            .arg("--monitor")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(e) => {
                eprintln!("risland: cannot run pw-dump: {e}");
                return;
            }
        };
        let mut items: HashMap<u32, Item> = HashMap::new();
        if let Some(stdout) = child.stdout.take() {
            // Each update is a JSON array of the objects that changed.
            let updates = serde_json::Deserializer::from_reader(BufReader::new(stdout))
                .into_iter::<Vec<PwObject>>();
            for batch in updates {
                let Ok(batch) = batch else { break };
                for object in &batch {
                    match item(object) {
                        Some(item) => items.insert(object.id, item),
                        None => items.remove(&object.id),
                    };
                }
                let now = privacy_of(&items);
                if !update(shared, |s| s.pipewire = now) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        // PipeWire went away, perhaps restarting: forget what it said.
        if !update(shared, |s| s.pipewire = Privacy::default()) {
            return;
        }
        std::thread::sleep(RESTART_DELAY);
    }
}

// ---------------------------------------------------------------- v4l2

fn is_video_device(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_prefix("video"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn video_devices() -> Vec<PathBuf> {
    fs::read_dir("/dev")
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| is_video_device(&e.file_name()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

/// Names of the processes, other than PipeWire's own, that hold a video
/// device open. Only this user's processes can be seen, which is enough.
fn v4l2_users() -> Vec<String> {
    let mut users = Vec::new();
    let Ok(procs) = fs::read_dir("/proc") else {
        return users;
    };
    for proc in procs.filter_map(Result::ok) {
        let pid = proc.file_name();
        if !pid
            .to_str()
            .is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let Ok(fds) = fs::read_dir(proc.path().join("fd")) else {
            continue;
        };
        let holds_camera = fds.filter_map(Result::ok).any(|fd| {
            fs::read_link(fd.path()).is_ok_and(|target| {
                target.parent() == Some(Path::new("/dev"))
                    && target.file_name().is_some_and(is_video_device)
            })
        });
        if !holds_camera {
            continue;
        }
        let comm = fs::read_to_string(proc.path().join("comm")).unwrap_or_default();
        let comm = comm.trim();
        if !PIPEWIRE_PROCESSES.contains(&comm) {
            users.push(comm.to_owned());
        }
    }
    users.sort();
    users.dedup();
    users
}

fn watch_v4l2(shared: &Mutex<Shared>) {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

    let inot = match inotify::init(CreateFlags::CLOEXEC) {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("risland: cannot watch cameras: {e}");
            return;
        }
    };
    let device_flags = WatchFlags::OPEN | WatchFlags::CLOSE_WRITE | WatchFlags::CLOSE_NOWRITE;
    let watch_devices = || {
        for device in video_devices() {
            // Watching a file twice keeps the one watch, so this is safe to repeat.
            let _ = inotify::add_watch(&inot, &device, device_flags);
        }
    };
    // `/dev` itself only for cameras plugged in or out: watching it for opens
    // would wake us for every `/dev/null`.
    if let Err(e) = inotify::add_watch(&inot, "/dev", WatchFlags::CREATE | WatchFlags::DELETE) {
        eprintln!("risland: cannot watch /dev: {e}");
    }
    watch_devices();
    if !update(shared, |s| s.v4l2 = v4l2_users()) {
        return;
    }

    let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
    let mut events = inotify::Reader::new(&inot, &mut buf);
    loop {
        let hotplug = match events.next() {
            Ok(event) => event.file_name().is_some(),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => {
                eprintln!("risland: camera watch stopped: {e}");
                return;
            }
        };
        if hotplug {
            watch_devices();
        }
        std::thread::sleep(V4L2_SETTLE);
        if !update(shared, |s| s.v4l2 = v4l2_users()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ffi::OsStr;

    use super::{Item, is_video_device, privacy_of};

    fn node(class: &str, running: bool, name: &str, device: bool) -> Item {
        Item::Node {
            class: class.into(),
            running,
            name: name.into(),
            device,
        }
    }

    fn link(output: u32, input: u32) -> Item {
        Item::Link { output, input }
    }

    #[test]
    fn finds_microphone_users() {
        let items = HashMap::from([
            (1, node("Audio/Source", true, "mic", true)),
            (2, node("Audio/Sink", true, "speakers", true)),
            (10, node("Stream/Input/Audio", true, "Firefox", false)),
            // Records the speakers' monitor, not the microphone.
            (11, node("Stream/Input/Audio", true, "OBS", false)),
            // Linked, but paused.
            (12, node("Stream/Input/Audio", false, "Discord", false)),
            (20, link(1, 10)),
            (21, link(2, 11)),
            (22, link(1, 12)),
        ]);
        let p = privacy_of(&items);
        assert_eq!(p.mic, vec!["Firefox".to_owned()], "only the mic recorder");
        assert!(p.camera.is_empty() && p.screen.is_empty(), "no video");
    }

    #[test]
    fn tells_cameras_from_screen_casts() {
        let items = HashMap::from([
            (1, node("Video/Source", true, "webcam", true)),
            (2, node("Video/Source", true, "xdph", false)),
            (3, node("Video/Source", false, "idle cam", true)),
            (10, node("Stream/Input/Video", true, "OBS", false)),
            (11, node("Stream/Input/Video", true, "Chromium", false)),
            (20, link(1, 10)),
            (21, link(2, 11)),
        ]);
        let p = privacy_of(&items);
        assert_eq!(p.camera, vec!["OBS".to_owned()], "camera user");
        assert_eq!(p.screen, vec!["Chromium".to_owned()], "screen viewer");
    }

    #[test]
    fn keeps_unnamed_users() {
        let items = HashMap::from([(1, node("Video/Source", true, "webcam", true))]);
        assert_eq!(
            privacy_of(&items).camera,
            vec![String::new()],
            "in use by something without a stream"
        );
    }

    #[test]
    fn matches_video_devices() {
        assert!(is_video_device(OsStr::new("video0")), "video0");
        assert!(is_video_device(OsStr::new("video12")), "video12");
        assert!(!is_video_device(OsStr::new("video")), "no number");
        assert!(!is_video_device(OsStr::new("video0p1")), "suffix");
        assert!(!is_video_device(OsStr::new("vhost-net")), "other");
    }
}
