//! The focused workspace and the keyboard layout, from niri or Hyprland IPC.
//!
//! Both are reported at start-up and whenever they change; a change the user
//! made (switching workspace or layout) is flagged so the island can announce it.

use std::collections::HashMap;
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use async_channel::Sender;
use serde_json::Value;

use crate::event::Event;
use crate::sources::xkb;

const RECONNECT_DELAY: Duration = Duration::from_secs(2);

/// niri's IPC socket. `NIRI_SOCKET` goes stale in terminals that outlive a
/// niri restart; then the newest socket for this Wayland display is used.
pub fn niri_socket() -> Option<PathBuf> {
    let named = PathBuf::from(env::var_os("NIRI_SOCKET")?);
    if named.exists() {
        return Some(named);
    }
    let runtime = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    let display = env::var("WAYLAND_DISPLAY").ok()?;
    let prefix = format!("niri.{display}.");
    std::fs::read_dir(runtime)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(&prefix) && name.ends_with(".sock")
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Names the running compositor instance, so state such as the lock file
/// is not shared with a leftover process from an earlier session.
pub fn instance_id() -> String {
    if let Some(name) = niri_socket().as_deref().and_then(Path::file_stem) {
        return name.to_string_lossy().into_owned();
    }
    env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default()
}

/// Starts the IPC listener for whichever supported compositor is running.
pub fn start(tx: Sender<Event>) {
    if env::var_os("NIRI_SOCKET").is_some() {
        crate::util::spawn("risland-niri", move || {
            run(&tx, "niri", || match niri_socket() {
                Some(socket) => niri_session(&socket, &tx),
                None => Err(std::io::Error::other("no niri socket found")),
            });
        });
    } else if let Ok(signature) = env::var("HYPRLAND_INSTANCE_SIGNATURE") {
        crate::util::spawn("risland-hyprland", move || {
            run(&tx, "Hyprland", || hyprland_session(&signature, &tx));
        });
    } else {
        eprintln!("risland: neither niri nor Hyprland detected, workspace info disabled");
    }
}

/// Runs `session` until the island goes away, reconnecting after failures.
fn run(tx: &Sender<Event>, name: &str, mut session: impl FnMut() -> std::io::Result<()>) {
    loop {
        match session() {
            Ok(()) => return,
            Err(e) => eprintln!("risland: {name} IPC: {e}; reconnecting"),
        }
        if tx.is_closed() {
            return;
        }
        thread::sleep(RECONNECT_DELAY);
    }
}

/// What a compositor event means for the island.
#[derive(Debug, PartialEq, Eq)]
enum Notice {
    /// The workspace shown on `output`; `None` means the focused one.
    Workspace {
        output: Option<String>,
        name: String,
        announce: bool,
    },
    Layout {
        name: String,
        announce: bool,
    },
}

impl Notice {
    fn into_event(self) -> Event {
        match self {
            Self::Workspace {
                output,
                name,
                announce,
            } => Event::Workspace {
                output,
                name,
                announce,
            },
            Self::Layout { name, announce } => Event::KeyboardLayout {
                short: xkb::short_name(&name),
                name,
                announce,
            },
        }
    }
}

/// Sends every notice; `Err` when the island has gone away.
fn send_all(tx: &Sender<Event>, notices: Vec<Notice>) -> Result<(), ()> {
    for notice in notices {
        tx.send_blocking(notice.into_event()).map_err(drop)?;
    }
    Ok(())
}

/// The workspace labels last reported, per output and for the focus, so
/// only changes are sent.
#[derive(Default)]
struct Reported {
    outputs: HashMap<String, String>,
    focused: Option<String>,
}

impl Reported {
    /// Reports `name` as shown on `output` (`None`: focused) if it changed, or
    /// always when `announce` is set.
    fn report(&mut self, output: Option<&str>, name: &str, announce: bool, out: &mut Vec<Notice>) {
        let last = match output {
            Some(o) => self.outputs.get(o),
            None => self.focused.as_ref(),
        };
        if !announce && last.map(String::as_str) == Some(name) {
            return;
        }
        match output {
            Some(o) => {
                self.outputs.insert(o.to_owned(), name.to_owned());
            }
            None => self.focused = Some(name.to_owned()),
        }
        out.push(Notice::Workspace {
            output: output.map(str::to_owned),
            name: name.to_owned(),
            announce,
        });
    }
}

// ---------------------------------------------------------------- niri

struct NiriWorkspace {
    label: String,
    output: Option<String>,
    active: bool,
}

#[derive(Default)]
struct NiriState {
    workspaces: HashMap<u64, NiriWorkspace>,
    focused: Option<u64>,
    reported: Reported,
    layouts: Vec<String>,
}

impl NiriState {
    /// Reports every output's active workspace and the focused one.
    /// `announce` marks workspace `id` as one the user just switched to.
    fn report(&mut self, announced: Option<u64>) -> Vec<Notice> {
        let mut out = Vec::new();
        let mut ids: Vec<&u64> = self.workspaces.keys().collect();
        ids.sort();
        for id in ids {
            let ws = &self.workspaces[id];
            if let (true, Some(output)) = (ws.active, &ws.output) {
                let announce = announced == Some(*id);
                self.reported
                    .report(Some(output), &ws.label, announce, &mut out);
            }
        }
        if let Some(ws) = self.focused.and_then(|id| self.workspaces.get(&id)) {
            let announce = announced.is_some() && announced == self.focused;
            self.reported.report(None, &ws.label, announce, &mut out);
        }
        out
    }

    fn handle(&mut self, event: &Value) -> Vec<Notice> {
        let mut out = Vec::new();
        if let Some(ev) = event.get("WorkspacesChanged") {
            self.workspaces.clear();
            for ws in ev["workspaces"].as_array().into_iter().flatten() {
                let Some(id) = ws["id"].as_u64() else {
                    continue;
                };
                let label = match ws["name"].as_str() {
                    Some(name) => name.to_owned(),
                    None => ws["idx"].as_u64().unwrap_or(0).to_string(),
                };
                if ws["is_focused"].as_bool() == Some(true) {
                    self.focused = Some(id);
                }
                self.workspaces.insert(
                    id,
                    NiriWorkspace {
                        label,
                        output: ws["output"].as_str().map(str::to_owned),
                        active: ws["is_active"].as_bool() == Some(true),
                    },
                );
            }
            out = self.report(None);
        } else if let Some(ev) = event.get("WorkspaceActivated") {
            let Some(id) = ev["id"].as_u64() else {
                return out;
            };
            let focused = ev["focused"].as_bool() == Some(true);
            let Some(output) = self.workspaces.get(&id).map(|w| w.output.clone()) else {
                return out;
            };
            let switched = !self.workspaces[&id].active || (focused && self.focused != Some(id));
            for (other, ws) in &mut self.workspaces {
                if ws.output == output {
                    ws.active = *other == id;
                }
            }
            if focused {
                self.focused = Some(id);
            }
            out = self.report((focused && switched).then_some(id));
        } else if let Some(ev) = event.get("KeyboardLayoutsChanged") {
            let layouts = &ev["keyboard_layouts"];
            self.layouts = layouts["names"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_str().map(str::to_owned))
                .collect();
            let current = layouts["current_idx"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok());
            if let Some(name) = current.and_then(|i| self.layouts.get(i)) {
                out.push(Notice::Layout {
                    name: name.clone(),
                    announce: false,
                });
            }
        } else if let Some(ev) = event.get("KeyboardLayoutSwitched") {
            let index = ev["idx"].as_u64().and_then(|i| usize::try_from(i).ok());
            if let Some(name) = index.and_then(|i| self.layouts.get(i)) {
                out.push(Notice::Layout {
                    name: name.clone(),
                    announce: true,
                });
            }
        }
        out
    }
}

/// Streams niri events until the connection fails. `Ok` means the island closed.
fn niri_session(socket: &Path, tx: &Sender<Event>) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(b"\"EventStream\"\n")?;
    stream.flush()?;
    let mut state = NiriState::default();
    for line in BufReader::new(stream).lines() {
        let line = line?;
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(err) = value.get("Err") {
            return Err(std::io::Error::other(format!(
                "niri refused the event stream: {err}"
            )));
        }
        if send_all(tx, state.handle(&value)).is_err() {
            return Ok(());
        }
    }
    Err(std::io::Error::other("connection closed"))
}

// ------------------------------------------------------------ Hyprland

#[derive(Default)]
struct HyprState {
    /// The monitor with the focus.
    monitor: Option<String>,
    reported: Reported,
    layout: Option<String>,
    /// The main keyboard; other devices report their own layouts.
    keyboard: Option<String>,
}

impl HyprState {
    /// `name` is now shown on `monitor` (`None`: the focused monitor).
    fn set_workspace(&mut self, monitor: Option<&str>, name: &str, announce: bool) -> Vec<Notice> {
        let mut out = Vec::new();
        if name.is_empty() || name.starts_with("special") {
            return out;
        }
        let monitor = monitor.map(str::to_owned).or_else(|| self.monitor.clone());
        let focused = monitor.is_none() || monitor == self.monitor;
        // Hyprland repeats events (v1 and v2); only real changes announce.
        let changed = |r: &Reported, m: Option<&str>| {
            let last = match m {
                Some(m) => r.outputs.get(m),
                None => r.focused.as_ref(),
            };
            last.map(String::as_str) != Some(name)
        };
        if let Some(m) = monitor.as_deref() {
            let announce = announce && focused && changed(&self.reported, Some(m));
            self.reported.report(Some(m), name, announce, &mut out);
        }
        if focused {
            let announce = announce && changed(&self.reported, None);
            self.reported.report(None, name, announce, &mut out);
        }
        out
    }

    fn set_layout(&mut self, layout: &str, announce: bool) -> Option<Notice> {
        if layout.is_empty() || self.layout.as_deref() == Some(layout) {
            return None;
        }
        self.layout = Some(layout.to_owned());
        Some(Notice::Layout {
            name: layout.to_owned(),
            announce,
        })
    }

    /// The state before any event: `j/monitors` and `j/devices` replies.
    fn initial(&mut self, monitors: &Value, devices: &Value) -> Vec<Notice> {
        let mut out = Vec::new();
        let monitors = monitors.as_array().cloned().unwrap_or_default();
        self.monitor = monitors
            .iter()
            .find(|m| m["focused"].as_bool() == Some(true))
            .and_then(|m| m["name"].as_str().map(str::to_owned));
        for m in &monitors {
            let (Some(name), Some(ws)) =
                (m["name"].as_str(), m["activeWorkspace"]["name"].as_str())
            else {
                continue;
            };
            out.extend(self.set_workspace(Some(name), ws, false));
        }
        let keyboards = devices["keyboards"].as_array().cloned().unwrap_or_default();
        let main = keyboards
            .iter()
            .find(|k| k["main"].as_bool() == Some(true))
            .or_else(|| keyboards.first());
        if let Some(main) = main {
            self.keyboard = main["name"].as_str().map(str::to_owned);
            if let Some(layout) = main["active_keymap"].as_str() {
                out.extend(self.set_layout(layout, false));
            }
        }
        out
    }

    fn handle(&mut self, line: &str) -> Vec<Notice> {
        let Some((kind, data)) = line.split_once(">>") else {
            return Vec::new();
        };
        match kind {
            // `workspacev2>>ID,NAME` on the focused monitor; `workspace>>NAME`
            // repeats it.
            "workspacev2" => {
                let name = data.split_once(',').map_or(data, |(_, n)| n);
                self.set_workspace(None, name, true)
            }
            "workspace" => self.set_workspace(None, data, true),
            // `focusedmon>>MONITOR,WORKSPACE`: focus moved to another monitor.
            "focusedmon" => match data.split_once(',') {
                Some((monitor, name)) => {
                    self.monitor = Some(monitor.to_owned());
                    self.set_workspace(Some(monitor), name, true)
                }
                None => Vec::new(),
            },
            // `moveworkspacev2>>ID,NAME,MONITOR`: a workspace moved monitors.
            "moveworkspacev2" => match data.splitn(3, ',').collect::<Vec<_>>()[..] {
                [_, name, monitor] => self.set_workspace(Some(monitor), name, false),
                _ => Vec::new(),
            },
            // `activelayout>>KEYBOARD,LAYOUT`, once for every keyboard device.
            "activelayout" => data
                .split_once(',')
                .and_then(|(keyboard, layout)| {
                    let other = self
                        .keyboard
                        .as_deref()
                        .is_some_and(|main| main != keyboard);
                    if other {
                        None
                    } else {
                        self.set_layout(layout, true)
                    }
                })
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn hyprland_dir(signature: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(runtime) = env::var_os("XDG_RUNTIME_DIR") {
        candidates.push(PathBuf::from(runtime).join("hypr").join(signature));
    }
    candidates.push(PathBuf::from("/tmp/hypr").join(signature));
    candidates
        .into_iter()
        .find(|p| p.join(".socket2.sock").exists())
}

/// Sends one request to Hyprland's command socket and parses the JSON reply.
fn hyprctl(dir: &Path, request: &str) -> Option<Value> {
    let mut stream = UnixStream::connect(dir.join(".socket.sock")).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).ok()?;
    serde_json::from_str(&reply).ok()
}

fn hyprland_session(signature: &str, tx: &Sender<Event>) -> std::io::Result<()> {
    let dir =
        hyprland_dir(signature).ok_or_else(|| std::io::Error::other("event socket not found"))?;
    let events = UnixStream::connect(dir.join(".socket2.sock"))?;
    let mut state = HyprState::default();
    let monitors = hyprctl(&dir, "j/monitors").unwrap_or(Value::Null);
    let devices = hyprctl(&dir, "j/devices").unwrap_or(Value::Null);
    if send_all(tx, state.initial(&monitors, &devices)).is_err() {
        return Ok(());
    }
    for line in BufReader::new(events).lines() {
        if send_all(tx, state.handle(&line?)).is_err() {
            return Ok(());
        }
    }
    Err(std::io::Error::other("connection closed"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{HyprState, NiriState, Notice};

    fn ws(output: Option<&str>, name: &str, announce: bool) -> Notice {
        Notice::Workspace {
            output: output.map(str::to_owned),
            name: name.into(),
            announce,
        }
    }

    fn layout(name: &str, announce: bool) -> Notice {
        Notice::Layout {
            name: name.into(),
            announce,
        }
    }

    fn niri_two_outputs() -> NiriState {
        let mut s = NiriState::default();
        let initial = json!({"WorkspacesChanged": {"workspaces": [
            {"id": 1, "idx": 1, "name": null, "output": "DP-2", "is_active": true, "is_focused": true},
            {"id": 2, "idx": 2, "name": "web", "output": "DP-2", "is_active": false, "is_focused": false},
            {"id": 3, "idx": 1, "name": null, "output": "DP-3", "is_active": true, "is_focused": false},
            {"id": 4, "idx": 2, "name": null, "output": "DP-3", "is_active": false, "is_focused": false},
        ]}});
        assert_eq!(
            s.handle(&initial),
            vec![
                ws(Some("DP-2"), "1", false),
                ws(Some("DP-3"), "1", false),
                ws(None, "1", false)
            ],
            "initial state is silent, per output and focused"
        );
        assert_eq!(
            s.handle(&initial),
            vec![],
            "unchanged state is not repeated"
        );
        s
    }

    #[test]
    fn niri_reports_each_output() {
        let mut s = niri_two_outputs();
        let same = json!({"WorkspaceActivated": {"id": 1, "focused": true}});
        assert_eq!(s.handle(&same), vec![], "already focused");
        let switch = json!({"WorkspaceActivated": {"id": 2, "focused": true}});
        assert_eq!(
            s.handle(&switch),
            vec![ws(Some("DP-2"), "web", true), ws(None, "web", true)],
            "switch is announced on its output and as the focus"
        );
        let other = json!({"WorkspaceActivated": {"id": 4, "focused": false}});
        assert_eq!(
            s.handle(&other),
            vec![ws(Some("DP-3"), "2", false)],
            "an unfocused output changes quietly"
        );
        let focus_other = json!({"WorkspaceActivated": {"id": 4, "focused": true}});
        assert_eq!(
            s.handle(&focus_other),
            vec![ws(Some("DP-3"), "2", true), ws(None, "2", true)],
            "focusing another output announces its workspace"
        );
    }

    #[test]
    fn niri_layouts() {
        let mut s = NiriState::default();
        let layouts = json!({"KeyboardLayoutsChanged": {"keyboard_layouts": {
            "names": ["English (US)", "Finnish"], "current_idx": 1}}});
        assert_eq!(
            s.handle(&layouts),
            vec![layout("Finnish", false)],
            "initial layout"
        );
        let switch = json!({"KeyboardLayoutSwitched": {"idx": 0}});
        assert_eq!(
            s.handle(&switch),
            vec![layout("English (US)", true)],
            "switch"
        );
        assert_eq!(
            s.handle(&json!({"SomeFutureEvent": {}})),
            vec![],
            "unknown event"
        );
    }

    fn hypr_two_monitors() -> HyprState {
        let mut s = HyprState::default();
        let monitors = json!([
            {"name": "DP-2", "focused": true, "activeWorkspace": {"id": 1, "name": "1"}},
            {"name": "DP-3", "focused": false, "activeWorkspace": {"id": 6, "name": "6"}},
        ]);
        let devices = json!({"keyboards": [
            {"name": "power-button", "active_keymap": "English (US)", "main": false},
            {"name": "at-kbd", "active_keymap": "Finnish", "main": true},
        ]});
        assert_eq!(
            s.initial(&monitors, &devices),
            vec![
                ws(Some("DP-2"), "1", false),
                ws(None, "1", false),
                ws(Some("DP-3"), "6", false),
                layout("Finnish", false),
            ],
            "initial"
        );
        s
    }

    #[test]
    fn hyprland_layouts() {
        let mut s = hypr_two_monitors();
        assert_eq!(
            s.handle("activelayout>>power-button,English (US)"),
            vec![],
            "other device"
        );
        assert_eq!(
            s.handle("activelayout>>at-kbd,English (US)"),
            vec![layout("English (US)", true)],
            "main keyboard"
        );
    }

    #[test]
    fn hyprland_workspaces() {
        let mut s = hypr_two_monitors();
        assert_eq!(
            s.handle("workspacev2>>3,3"),
            vec![ws(Some("DP-2"), "3", true), ws(None, "3", true)],
            "switch on the focused monitor"
        );
        assert_eq!(s.handle("workspace>>3"), vec![], "v1 duplicate");
        assert_eq!(
            s.handle("workspacev2>>-98,special:magic"),
            vec![],
            "special"
        );
        assert_eq!(
            s.handle("focusedmon>>DP-3,6"),
            vec![ws(None, "6", true)],
            "focus moves to the other monitor's workspace"
        );
        assert_eq!(
            s.handle("workspacev2>>7,7"),
            vec![ws(Some("DP-3"), "7", true), ws(None, "7", true)],
            "now switches happen on DP-3"
        );
        assert_eq!(
            s.handle("moveworkspacev2>>8,8,DP-2"),
            vec![ws(Some("DP-2"), "8", false)],
            "a workspace moved to DP-2"
        );
        assert_eq!(s.handle("garbage"), vec![], "garbage");
    }
}
