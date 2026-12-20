//! Rex server status: online or not, and its sessions.
//! Polled with the `rex` CLI. The probe never starts a server.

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
const QUERY: &str = "return { sessions = rex.call(\"session.list\") }";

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
    parse(&serde_json::from_str(&out.ok()?.ok()?).ok()?)
}

fn parse(data: &Value) -> Option<RexStatus> {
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
    Some(RexStatus { sessions })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse;

    #[test]
    fn parses_sessions() {
        let data = json!({
            "sessions": {"sessions": [
                {"label": "main", "session_id": "session:1"},
                {"session_id": "session:2"},
            ]},
        });
        let status = parse(&data).expect("valid reply");
        assert_eq!(
            status.sessions,
            vec!["main".to_owned(), "session:2".to_owned()],
            "labels, else ids"
        );
    }

    #[test]
    fn rejects_replies_without_lists() {
        assert!(parse(&json!({"error": "nope"})).is_none(), "error reply");
    }
}
