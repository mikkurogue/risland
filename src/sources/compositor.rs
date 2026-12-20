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

/// Starts the IPC listener for whichever supported compositor is running.
pub fn start(tx: Sender<Event>) {
    if let Some(socket) = env::var_os("NIRI_SOCKET") {
        crate::util::spawn("risland-niri", move || {
            run(&tx, "niri", || niri_session(Path::new(&socket), &tx));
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
    Workspace { name: String, announce: bool },
    Layout { name: String, announce: bool },
}

impl Notice {
    fn into_event(self) -> Event {
        match self {
            Self::Workspace { name, announce } => Event::Workspace { name, announce },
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

// ---------------------------------------------------------------- niri

#[derive(Default)]
struct NiriState {
    /// Workspace id to the label shown for it.
    workspaces: HashMap<u64, String>,
    focused: Option<u64>,
    /// The label last reported, so renames and reindexing are reported too.
    reported: Option<String>,
    layouts: Vec<String>,
}

impl NiriState {
    fn report_focused(&mut self, announce: bool) -> Option<Notice> {
        let label = self
            .focused
            .and_then(|id| self.workspaces.get(&id))?
            .clone();
        if !announce && self.reported.as_ref() == Some(&label) {
            return None;
        }
        self.reported = Some(label.clone());
        Some(Notice::Workspace {
            name: label,
            announce,
        })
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
                self.workspaces.insert(id, label);
            }
            out.extend(self.report_focused(false));
        } else if let Some(ev) = event.get("WorkspaceActivated") {
            let id = ev["id"].as_u64();
            if ev["focused"].as_bool() == Some(true) && id.is_some() && id != self.focused {
                self.focused = id;
                out.extend(self.report_focused(true));
            }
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
    workspace: Option<String>,
    layout: Option<String>,
    /// The main keyboard; other devices report their own layouts.
    keyboard: Option<String>,
}

impl HyprState {
    fn set_workspace(&mut self, name: &str, announce: bool) -> Option<Notice> {
        if name.is_empty() || name.starts_with("special") || self.workspace.as_deref() == Some(name)
        {
            return None;
        }
        self.workspace = Some(name.to_owned());
        Some(Notice::Workspace {
            name: name.to_owned(),
            announce,
        })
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

    /// The state before any event: `j/activeworkspace` and `j/devices` replies.
    fn initial(&mut self, workspace: &Value, devices: &Value) -> Vec<Notice> {
        let mut out = Vec::new();
        if let Some(name) = workspace["name"].as_str() {
            out.extend(self.set_workspace(name, false));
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
        let notice = match kind {
            // `workspacev2>>ID,NAME`; the older `workspace>>NAME` repeats it.
            "workspacev2" => {
                self.set_workspace(data.split_once(',').map_or(data, |(_, n)| n), true)
            }
            "workspace" => self.set_workspace(data, true),
            // `focusedmon>>MONITOR,WORKSPACE`: focus moved to another monitor.
            "focusedmon" => data
                .split_once(',')
                .and_then(|(_, name)| self.set_workspace(name, true)),
            // `activelayout>>KEYBOARD,LAYOUT`, once for every keyboard device.
            "activelayout" => data.split_once(',').and_then(|(keyboard, layout)| {
                let other = self
                    .keyboard
                    .as_deref()
                    .is_some_and(|main| main != keyboard);
                if other {
                    None
                } else {
                    self.set_layout(layout, true)
                }
            }),
            _ => None,
        };
        notice.into_iter().collect()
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
    let workspace = hyprctl(&dir, "j/activeworkspace").unwrap_or(Value::Null);
    let devices = hyprctl(&dir, "j/devices").unwrap_or(Value::Null);
    if send_all(tx, state.initial(&workspace, &devices)).is_err() {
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

    fn ws(name: &str, announce: bool) -> Notice {
        Notice::Workspace {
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

    #[test]
    fn niri_reports_state_and_announces_switches() {
        let mut s = NiriState::default();
        let initial = json!({"WorkspacesChanged": {"workspaces": [
            {"id": 1, "idx": 1, "name": null, "output": "DP-1", "is_focused": true},
            {"id": 2, "idx": 2, "name": "web", "output": "DP-1", "is_focused": false},
        ]}});
        assert_eq!(
            s.handle(&initial),
            vec![ws("1", false)],
            "initial state is silent"
        );
        assert_eq!(
            s.handle(&initial),
            vec![],
            "unchanged state is not repeated"
        );
        let same = json!({"WorkspaceActivated": {"id": 1, "focused": true}});
        assert_eq!(s.handle(&same), vec![], "already focused");
        let switch = json!({"WorkspaceActivated": {"id": 2, "focused": true}});
        assert_eq!(
            s.handle(&switch),
            vec![ws("web", true)],
            "switch is announced"
        );
        let other_output = json!({"WorkspaceActivated": {"id": 1, "focused": false}});
        assert_eq!(s.handle(&other_output), vec![], "unfocused output");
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

    #[test]
    fn hyprland_initial_state() {
        let mut s = HyprState::default();
        let workspace = json!({"id": 3, "name": "3"});
        let devices = json!({"keyboards": [
            {"name": "power-button", "active_keymap": "English (US)", "main": false},
            {"name": "at-kbd", "active_keymap": "Finnish", "main": true},
        ]});
        assert_eq!(
            s.initial(&workspace, &devices),
            vec![ws("3", false), layout("Finnish", false)],
            "initial"
        );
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
    fn hyprland_events() {
        let mut s = HyprState::default();
        assert_eq!(
            s.handle("workspacev2>>3,3"),
            vec![ws("3", true)],
            "v2 event"
        );
        assert_eq!(s.handle("workspace>>3"), vec![], "v1 duplicate");
        assert_eq!(
            s.handle("workspacev2>>-98,special:magic"),
            vec![],
            "special"
        );
        assert_eq!(
            s.handle("focusedmon>>DP-2,7"),
            vec![ws("7", true)],
            "monitor focus"
        );
        assert_eq!(s.handle("garbage"), vec![], "garbage");
    }
}
