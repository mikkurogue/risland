//! Bluetooth devices connecting and disconnecting, from BlueZ on the system
//! bus.
//!
//! Only signals are watched, and a device is queried only after BlueZ spoke
//! about it, so a system without Bluetooth never has `bluetoothd` started on
//! its behalf: BlueZ is D-Bus activatable, and any call would start it.

use std::time::Duration;

use async_channel::Sender;
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::event::Event;
use crate::sources::dbus_value::{as_bool, as_i64, as_str};

const BLUEZ: &str = "org.bluez";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const BATTERY_IFACE: &str = "org.bluez.Battery1";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// Devices report their battery a moment after connecting; wait for it.
const BATTERY_WAIT: Duration = Duration::from_millis(1500);

pub fn start(tx: Sender<Event>) {
    let conn = match zbus::blocking::connection::Builder::system()
        .map(|b| b.method_timeout(CALL_TIMEOUT))
        .and_then(zbus::blocking::connection::Builder::build)
    {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("risland: no system bus, Bluetooth disabled: {e}");
            return;
        }
    };
    // Watch every PropertiesChanged, from any Bluetooth interface: the
    // device properties and the battery properties are two signals.
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BLUEZ)
        .and_then(|b| b.interface(PROPERTIES_IFACE))
        .and_then(|b| b.member("PropertiesChanged"))
        .map(|b| b.build().to_owned());
    let iter = match rule.and_then(|rule| MessageIterator::for_match_rule(rule, &conn, Some(64))) {
        Ok(iter) => iter,
        Err(e) => {
            eprintln!("risland: cannot watch Bluetooth devices: {e}");
            return;
        }
    };
    let (seed_conn, seed_tx) = (conn.clone(), tx.clone());
    crate::util::spawn("risland-bluetooth-seed", move || {
        seed_connected(&seed_conn, &seed_tx);
    });
    crate::util::spawn("risland-bluetooth", move || {
        for msg in iter {
            let Ok(msg) = msg else { return };
            let Some(path) = msg.header().path().map(|p| p.to_string()) else {
                continue;
            };
            let body = msg.body();
            let Ok((iface, changed, _)) = body.deserialize::<(
                String,
                std::collections::HashMap<String, Value<'_>>,
                Vec<String>,
            )>() else {
                continue;
            };
            match iface.as_str() {
                DEVICE_IFACE => {
                    if let Some(connected) = changed.get("Connected").and_then(as_bool) {
                        let (conn, tx) = (conn.clone(), tx.clone());
                        // Off the signal thread: a connection waits for the battery.
                        crate::util::spawn("risland-bluetooth-announce", move || {
                            announce(&conn, &tx, &path, connected);
                        });
                    }
                }
                BATTERY_IFACE => {
                    let percent = changed
                        .get("Percentage")
                        .and_then(as_i64)
                        .and_then(|p| u8::try_from(p).ok())
                        .filter(|p| *p <= 100);
                    if let Some(percent) = percent {
                        let (conn, tx) = (conn.clone(), tx.clone());
                        // Off the signal thread: reading the name is a
                        // round trip.
                        crate::util::spawn("risland-bluetooth-battery", move || {
                            // Only report the battery while the device
                            // is still connected.
                            let still = get(&conn, &path, DEVICE_IFACE, "Connected")
                                .and_then(|v| as_bool(&v));
                            if still == Some(true) {
                                let name = device_name(&conn, &path);
                                let _ = tx.send_blocking(Event::Bluetooth {
                                    id: path.clone(),
                                    name,
                                    connected: true,
                                    battery: Some(percent),
                                    announce: false,
                                });
                            }
                        });
                    }
                }
                _ => {}
            }
        }
    });
}

fn get(conn: &Connection, path: &str, iface: &str, name: &str) -> Option<OwnedValue> {
    conn.call_method(
        Some(BLUEZ),
        path,
        Some(PROPERTIES_IFACE),
        "Get",
        &(iface, name),
    )
    .ok()?
    .body()
    .deserialize::<OwnedValue>()
    .ok()
}

fn device_name(conn: &Connection, path: &str) -> String {
    ["Alias", "Name"]
        .iter()
        .find_map(|key| {
            let v = get(conn, path, DEVICE_IFACE, key)?;
            as_str(&v).map(str::to_owned)
        })
        .unwrap_or_else(|| "Bluetooth device".to_owned())
}

fn announce(conn: &Connection, tx: &Sender<Event>, path: &str, connected: bool) {
    if connected {
        std::thread::sleep(BATTERY_WAIT);
        // It may have dropped again while we waited.
        let still = get(conn, path, DEVICE_IFACE, "Connected").and_then(|v| as_bool(&v));
        if still == Some(false) {
            return;
        }
    }
    let name = device_name(conn, path);
    let battery = if connected {
        get(conn, path, BATTERY_IFACE, "Percentage")
            .and_then(|v| as_i64(&v))
            .and_then(|p| u8::try_from(p).ok())
            .filter(|p| *p <= 100)
    } else {
        None
    };
    let _ = tx.send_blocking(Event::Bluetooth {
        id: path.to_owned(),
        name,
        connected,
        battery,
        announce: true,
    });
}

/// Reports already-connected devices without starting `bluetoothd`: the
/// name-owner check is answered by the bus daemon itself.
fn seed_connected(conn: &Connection, tx: &Sender<Event>) {
    let owned = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(BLUEZ,),
        )
        .ok()
        .and_then(|reply| reply.body().deserialize::<bool>().ok())
        .unwrap_or(false);
    if !owned {
        return;
    }
    let Ok(reply) = conn.call_method(
        Some(BLUEZ),
        "/",
        Some("org.freedesktop.DBus.ObjectManager"),
        "GetManagedObjects",
        &(),
    ) else {
        return;
    };
    let body = reply.body();
    let Ok(objects) = body.deserialize::<std::collections::HashMap<
        OwnedObjectPath,
        std::collections::HashMap<String, std::collections::HashMap<String, OwnedValue>>,
    >>() else {
        return;
    };
    for (path, ifaces) in objects {
        let path = path.to_string();
        let Some(device) = ifaces.get(DEVICE_IFACE) else {
            continue;
        };
        if device.get("Connected").and_then(|v| as_bool(v)) != Some(true) {
            continue;
        }
        let name = ["Alias", "Name"]
            .iter()
            .find_map(|key| device.get(*key).and_then(|v| as_str(v)).map(str::to_owned))
            .unwrap_or_else(|| "Bluetooth device".to_owned());
        let battery = ifaces
            .get(BATTERY_IFACE)
            .and_then(|battery| battery.get("Percentage"))
            .and_then(|v| as_i64(v))
            .and_then(|p| u8::try_from(p).ok())
            .filter(|p| *p <= 100);
        let _ = tx.send_blocking(Event::Bluetooth {
            id: path,
            name,
            connected: true,
            battery,
            announce: false,
        });
    }
}
