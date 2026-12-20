# risland

An iOS-style dynamic island for [niri](https://github.com/YaLTeR/niri) and
[Hyprland](https://hyprland.org), written in Rust with [GPUI](https://gpui.rs).

A black pill at the top of the screen shows the clock, plus the current track
(cover, title, artist, equaliser) when a media player is active. It morphs
with spring animations into short-lived activities:

- volume and brightness changes
- workspace switches and keyboard-layout switches (niri and Hyprland IPC)
- charger plugged in, low battery

Click the island to expand it into a media player (seek bar, previous,
play/pause, next) or, with no player, a large clock with date and battery.
Middle-click toggles play/pause; scrolling over the island changes the volume.
Clicks next to the island go through to the windows below.

## Building

```sh
cargo build --release
```

GPUI needs the usual Wayland, Vulkan, xkbcommon and fontconfig development
files. At runtime risland uses `wpctl` or `pactl` (plus `stdbuf`) for volume
and `fc-match` to pick a font; each is optional.

## Running

```kdl
// niri: ~/.config/niri/config.kdl
spawn-at-startup "risland"
```

```ini
# Hyprland: ~/.config/hypr/hyprland.conf
exec-once = risland
```

Only one instance runs per Wayland session.

## Configuration

`$XDG_CONFIG_HOME/risland/config.toml` (or `-c FILE`). Every key is optional;
these are the defaults:

```toml
# output = "DP-1"             # connector name; unset uses the default output
layer = "top"                 # background | bottom | top | overlay
margin_top = 6
ignore_exclusive_zones = false # true: sit over bars instead of below them
idle = "info"                 # info (clock + media) | pill (empty) | hidden
clock_24h = true
# font = "Inter"              # unset uses fontconfig's sans-serif
hud_timeout_ms = 1800
media = true
volume = true
brightness = true
battery = true
workspaces = true
keyboard_layout = true
low_battery_levels = [20, 10, 5]
```

Unknown keys are an error, so typos do not pass silently.
