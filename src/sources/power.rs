//! The power menu: built-in defaults, a list from the config, or the output
//! of a user script, read again each time the menu opens.
//!
//! A script prints one action a line, `Label<TAB>command`, with an optional
//! third field `confirm`. It may instead print a JSON array of
//! `{"label": …, "command": …, "confirm": …}` objects.

use std::process::{Command, Stdio};
use std::time::Duration;

use async_channel::Sender;

use crate::event::{Event, PowerAction};

const SCRIPT_TIMEOUT: Duration = Duration::from_secs(5);

fn action(label: &str, command: &str, confirm: bool) -> PowerAction {
    PowerAction {
        label: label.to_owned(),
        command: command.to_owned(),
        confirm,
    }
}

/// Lock, suspend, log out, reboot and shut down, for the running compositor.
pub fn defaults() -> Vec<PowerAction> {
    let logout = if std::env::var_os("NIRI_SOCKET").is_some() {
        "niri msg action quit --skip-confirmation"
    } else if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        "hyprctl dispatch exit"
    } else {
        "loginctl terminate-session \"$XDG_SESSION_ID\""
    };
    vec![
        action("Lock", "loginctl lock-session", false),
        action("Suspend", "systemctl suspend", false),
        action("Log out", logout, true),
        action("Restart", "systemctl reboot", true),
        action("Shut down", "systemctl poweroff", true),
    ]
}

/// Where the menu's entries come from.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PowerConfig {
    /// A shell command whose output lists the actions.
    pub command: Option<String>,
    /// A fixed list of actions; used when `command` is unset.
    pub actions: Option<Vec<PowerAction>>,
}

/// Resolves the menu on a background thread and sends `Event::PowerMenu`.
pub fn load(cfg: &PowerConfig, tx: Sender<Event>) {
    let cfg = cfg.clone();
    crate::util::spawn("risland-power", move || {
        let actions = match &cfg.command {
            Some(command) => run_script(command).unwrap_or_else(|e| {
                eprintln!("risland: power command failed: {e}");
                defaults()
            }),
            None => cfg.actions.clone().unwrap_or_else(defaults),
        };
        let _ = tx.send_blocking(Event::PowerMenu(actions));
    });
}

fn run_script(command: &str) -> Result<Vec<PowerAction>, String> {
    let mut child = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("no output")?;
    let (out_tx, out_rx) = std::sync::mpsc::channel();
    crate::util::spawn("risland-power-read", move || {
        let mut out = String::new();
        let _ = out_tx.send(std::io::Read::read_to_string(&mut { stdout }, &mut out).map(|_| out));
    });
    let out = out_rx.recv_timeout(SCRIPT_TIMEOUT);
    if out.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let out = out
        .map_err(|_| "timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    let actions = parse(&out)?;
    if actions.is_empty() {
        return Err("printed no actions".into());
    }
    Ok(actions)
}

fn parse(out: &str) -> Result<Vec<PowerAction>, String> {
    if out.trim_start().starts_with('[') {
        return serde_json::from_str(out).map_err(|e| format!("bad JSON: {e}"));
    }
    Ok(out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let label = parts.next()?.trim();
            let command = parts.next()?.trim();
            let confirm = parts.next().is_some_and(|c| c.trim() == "confirm");
            (!label.is_empty() && !command.is_empty()).then(|| action(label, command, confirm))
        })
        .collect())
}

/// Runs an action's command in the background.
pub fn run(action: &PowerAction) {
    let command = action.command.clone();
    crate::util::spawn("risland-power-run", move || {
        if let Err(e) = Command::new("sh").args(["-c", &command]).status() {
            eprintln!("risland: {command}: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{action, parse};

    #[test]
    fn parses_tab_separated_lines() {
        let out = "Lock\tloginctl lock-session\n\nReboot\tsystemctl reboot\tconfirm\nbroken line\n";
        assert_eq!(
            parse(out),
            Ok(vec![
                action("Lock", "loginctl lock-session", false),
                action("Reboot", "systemctl reboot", true),
            ]),
            "lines"
        );
    }

    #[test]
    fn parses_json() {
        let out = r#"[{"label": "Off", "command": "poweroff", "confirm": true}]"#;
        assert_eq!(
            parse(out),
            Ok(vec![action("Off", "poweroff", true)]),
            "json"
        );
        assert!(parse("[{\"label\": 1}]").is_err(), "bad json is an error");
    }
}
