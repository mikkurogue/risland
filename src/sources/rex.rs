//! Rex server status: online or not, its sessions and connected clients.
//! Polled with the `rex` CLI, the same query the Waybar module uses. The
//! probe never starts a server and leaves its own connection out of the count.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use async_channel::Sender;
use serde_json::Value;

use crate::event::{Event, RexStatus};

const INTERVAL: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(4);
const QUERY: &str = "return { sessions = rex.call(\"session.list\"), \
                     clients = rex.call(\"client.list\") }";

/// Starts polling if the `rex` CLI is installed; otherwise does nothing.
pub fn start(tx: Sender<Event>) -> bool {
    if crate::util::find_program("rex").is_none() {
        return false;
    }
    crate::util::spawn("risland-rex", move || {
        let mut last: Option<Option<RexStatus>> = None;
        loop {
            let now = probe();
            if last.as_ref() != Some(&now) {
                if tx.send_blocking(Event::Rex(now.clone())).is_err() {
                    return;
                }
                last = Some(now);
            }
            thread::sleep(INTERVAL);
        }
    });
    true
}

/// One query. `None` when the server is down or does not answer in time.
fn probe() -> Option<RexStatus> {
    let mut child = Command::new("rex")
        .args([
            "--autostart=false",
            "--timeout=2s",
            "do",
            "-e",
            QUERY,
            "--json",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pid = child.id();
    // Read on another thread so a full pipe cannot stall the child while we wait.
    let mut stdout = child.stdout.take()?;
    let (out_tx, out_rx) = mpsc::channel();
    crate::util::spawn("risland-rex-read", move || {
        let mut out = String::new();
        let _ = out_tx.send(stdout.read_to_string(&mut out).map(|_| out));
    });
    let out = out_rx.recv_timeout(TIMEOUT);
    if out.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    parse(&serde_json::from_str(&out.ok()?.ok()?).ok()?, pid)
}

fn parse(data: &Value, own_pid: u32) -> Option<RexStatus> {
    let sessions = data.get("sessions")?["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            s["label"]
                .as_str()
                .or_else(|| s["session_id"].as_str())
                .unwrap_or("?")
                .to_owned()
        })
        .collect();
    let clients = data.get("clients")?["clients"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["connection_state"].as_str() == Some("connected"))
        .filter(|c| c["principal"]["pid"].as_u64() != Some(u64::from(own_pid)))
        .map(|c| {
            let info = &c["info"];
            info["label"]
                .as_str()
                .or_else(|| info["name"].as_str())
                .unwrap_or("?")
                .to_owned()
        })
        .collect();
    Some(RexStatus { sessions, clients })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse;

    #[test]
    fn parses_and_drops_the_probe() {
        let data = json!({
            "sessions": {"sessions": [{"label": "main", "session_id": "session:1"}]},
            "clients": {"clients": [
                {"connection_state": "connected", "info": {"label": "laptop", "name": "Rex"},
                 "principal": {"kind": "tailscale"}},
                {"connection_state": "connected", "info": {"name": "rex"},
                 "principal": {"pid": 42}},
                {"connection_state": "disconnected", "info": {"label": "gone"},
                 "principal": {}},
            ]},
        });
        let status = parse(&data, 42).expect("valid reply");
        assert_eq!(status.sessions, vec!["main".to_owned()], "sessions");
        assert_eq!(
            status.clients,
            vec!["laptop".to_owned()],
            "only other live clients"
        );
    }

    #[test]
    fn rejects_replies_without_lists() {
        assert!(parse(&json!({"error": "nope"}), 1).is_none(), "error reply");
    }
}
