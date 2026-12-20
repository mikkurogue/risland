//! Data sources. Each one reports through `Event`s on a channel the island reads.

pub mod art;
pub mod audio;
pub mod bluetooth;
pub mod compositor;
pub mod dbus_value;
pub mod mpris;
pub mod notifications;
pub mod power;
pub mod privacy;
pub mod rex;
pub mod sysfs;
pub mod tray;
pub mod xkb;
