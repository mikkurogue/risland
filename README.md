# risland

An iOS-style dynamic island for [niri](https://github.com/YaLTeR/niri) and
[Hyprland](https://hyprland.org), written in Rust with [GPUI](https://gpui.rs).

<img width="226" height="54" alt="image" src="https://github.com/user-attachments/assets/26890e3e-bd59-4a0c-ad64-7f44a827d667" />
<img width="295" height="44" alt="image" src="https://github.com/user-attachments/assets/cd9e6622-aa59-4e78-9059-ee2f0822c7f4" />

<img width="468" height="303" alt="image" src="https://github.com/user-attachments/assets/0797f0b1-7064-480a-a1a8-05ec57c43461" />
<img width="461" height="415" alt="image" src="https://github.com/user-attachments/assets/d17e5645-a69d-4bd0-93db-2b463fca4e15" />



A black pill at the top of the screen shows the current workspace, the
keyboard layout and the clock. On the right it shows an equaliser while a
media player is active, the [Rex](#rex) server status, and a bell with the
number of unread notifications. It morphs with spring animations into
short-lived activities:

- volume and brightness changes
- workspace switches and keyboard-layout switches (niri and Hyprland IPC)
- charger plugged in, low battery
- Bluetooth devices connecting and disconnecting, with their battery level in the panel
- connected controllers' and headsets' battery levels in the panel
- notifications: risland is a notification daemon (org.freedesktop.Notifications)

Click the island to expand it into a panel. The panel shows a media player
(seek bar, previous, play/pause, next) under a row with the time, date and
battery or, with no player, a large clock with the date and battery. Below that come recent notifications, the system tray,
the Rex status and a [power menu](#power-menu). Middle-click toggles
play/pause; scrolling over the island changes the volume. Clicks next to the
island go through to the windows below.

### Tray

Tray items use the StatusNotifierItem protocol. If a bar such as Waybar
already runs a tray watcher, risland shows the same items alongside it.
Left-click activates an item, right-click opens its menu, middle-click runs
its secondary action. Run `xembedsniproxy` to also see old XEmbed tray icons.

### Notifications

Only one notification daemon can run at a time. Stop swaync, mako or dunst
before starting risland; otherwise risland waits and takes over when the other
daemon exits. Click a popup to run its default action; right-click hides it.

Popups always go away by themselves. An app's own display time is used when
it gives one, otherwise `notification_timeout_ms`. A popup under the pointer
stays a little longer, but never past `notification_max_ms`, critical ones
included. A notification that has left the screen is still in the panel's
history.

The moon button in the panel turns on Do Not Disturb. New notifications then
go straight to the panel's history without a popup; critical ones still pop
up. While it is on, a moon replaces the bell in the compact island, and stays
there even with nothing unread. `dnd = true` starts risland with it on.

Most daemons are started on demand over D-Bus, so a stopped daemon comes back
with the next notification or the next time its client runs. Masking its
service stops that. `--runtime` makes the mask last only until the next
reboot; leave it out to make it permanent. With dunst:

```sh
# Hand notifications to risland
systemctl --user stop dunst
systemctl --user mask --runtime dunst
risland &

# Hand them back to dunst (risland must exit first: it holds the name)
pkill -x risland
systemctl --user unmask --runtime dunst
systemctl --user start dunst
```

For swaync or mako, use `swaync` or `mako` as the service name instead of
`dunst`. If your compositor config also starts the daemon directly
(`spawn-at-startup "dunst"`, `exec-once = dunst`), remove that line too.
Otherwise it comes back at your next login.

### Privacy indicators

While an app records from a microphone, uses a camera or shares the screen,
the compact island shows an orange microphone, a green camera or a blue
screen. The panel names the apps.

Microphone and screen sharing are read from PipeWire with `pw-dump`, which
ships with PipeWire's tools; without it only cameras are shown. Screen shares
are the PipeWire streams that xdg-desktop-portal-hyprland, niri and other
portals create. Cameras are found both ways: through PipeWire, and by
watching `/dev/video*` for apps such as browsers that open the camera
directly.

### Calendar

Click the date in the expanded panel to show a month calendar in place of the
media player or the clock. The arrows change the month, Today returns to the
current month and picks today, and clicking a day picks it. Below the grid,
type an event title and press Enter or click Add to save it on the picked day;
the ✕ on an event removes it, and days with events show a dot. Events are
shared by every island and kept in `$XDG_DATA_HOME/risland/calendar.json`.
Click the date again (or the calendar's close button) to go back. Set
`calendar = false` to turn the calendar off.

While an event title is being edited the island takes keyboard focus; press
Escape or close the calendar to give it back.

### Timer

The timer button in the panel's footer opens the timer. Scroll the hour and
minute wheels, or click the value above or below, then press Start. The five
durations used most recently are listed underneath; click one to start it
again. They are kept in `$XDG_STATE_HOME/risland/timers`.

While it runs, the time left shows in the compact island and on the footer
button, where you can pause or cancel it. When it runs out the island turns
into an alert with Repeat and Stop, even during Do Not Disturb; clicking the
alert anywhere else stops it too. The sound is the freedesktop
`alarm-clock-elapsed`, played with `canberra-gtk-play`, or with `pw-play` or
`paplay` when the sound theme is installed. Without any of them the timer is
silent.

### Rex

Shown only when the `rex` CLI is in `PATH`: a green dot with the number of
connected clients, or a red dot while the server is down. risland checks every
10 seconds with `rex --autostart=false`, so it never starts a server.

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
# output = ["DP-2", "DP-3"]   # one island per output; a single name works too;
                              # unset uses the default output
layer = "top"                 # background | bottom | top | overlay
margin_top = 6
ignore_exclusive_zones = false # true: sit over bars instead of below them
reserve_space = true          # false: float over windows instead
idle = "info"                 # info (clock + media) | pill (empty) | hidden
clock_24h = true
date_format = "%A, %-d %B"    # strftime, for the date in the panel
calendar = true               # month calendar in the panel; click the date to open it
# font = "Inter"              # unset uses fontconfig's sans-serif
hud_timeout_ms = 1800
media = true
volume = true
brightness = true
battery = true
workspaces = true
keyboard_layout = true
low_battery_levels = [20, 10, 5]
rex = true                    # only takes effect when `rex` is installed
tray = true
notifications = true          # act as the notification daemon
notification_history = 20
notification_timeout_ms = 5000 # popups whose app sets no time, or asks to stay
notification_max_ms = 10000   # no popup stays longer, even under the pointer
dnd = false                   # start with Do Not Disturb on
timer = true                  # countdown timer in the panel
timer_sound = true            # play a sound when it runs out
privacy = true                # microphone, camera and screen share indicators
bluetooth = true              # announce Bluetooth devices connecting and
                              # show their battery levels in the panel
devices = true                # show connected headset and controller
                              # batteries in the panel

[power]                       # see "Power menu" below
# command = "~/.config/risland/power.sh"
# actions = [ { label = "Shut down", command = "systemctl poweroff", confirm = true } ]
```

Unknown keys are an error, so typos do not pass silently.

risland reloads the file when it changes, and a short "Config · Reloaded"
activity confirms it; a file that does not parse shows "Config error" and
the old settings stay. Turning a feature on starts what it needs, and turning
one off hides it; `notifications = false` also hands the daemon's name back
for another daemon to take. Only `output`, `layer`, `margin_top`, `height`,
`reserve_space` and `ignore_exclusive_zones` cannot change on a running
surface: changing one restarts risland in place, which clears the
notification history and a running timer.

### Multiple monitors

`output` takes one connector name or a list, and each output in it gets its
own island. Names come from `niri msg outputs` or `hyprctl monitors`. Every
island shows the workspace active on its own output. Media, tray, Rex and
notifications are shared: a notification pops up on every island, and
dismissing it, or opening a panel to read it, does so on all of them. Names
that match no output are skipped with a warning. If none match, one island
opens where the compositor puts it, and it follows the focused workspace.

### Reserving space

By default the island claims a strip at the top of the output, the way a bar
does. Windows are then laid out below the compact island, and below any bar
above it. Only the compact size is reserved: the expanded panel, popups and
menus still open over windows. Set `reserve_space = false` to let the island
float over windows instead.

`ignore_exclusive_zones = true` turns the reservation off, because a surface
that sits over other bars cannot also reserve space below them. Setting both
`reserve_space = true` and `ignore_exclusive_zones = true` is an error.

## Power menu

The power button in the expanded panel opens a list of actions. Clicking an
action runs its command with `sh -c`, then the island collapses. An action
marked `confirm` needs a second click: the first one turns the row red and
asks "Click again to …". Right-click the island to disarm it; the ✕ in the
menu's title closes the menu.

With no `[power]` section, the menu holds:

| Label     | Command                                          | Confirm |
|-----------|--------------------------------------------------|---------|
| Lock      | `loginctl lock-session`                          | no      |
| Suspend   | `systemctl suspend`                              | no      |
| Log out   | `niri msg action quit --skip-confirmation`, `hyprctl dispatch exit`, or `loginctl terminate-session "$XDG_SESSION_ID"` elsewhere | yes |
| Restart   | `systemctl reboot`                               | yes     |
| Shut down | `systemctl poweroff`                             | yes     |

`loginctl lock-session` only locks if a locker listens for it, for example
`hypridle` or `swayidle -w lock 'swaylock'`. Otherwise set Lock's command to
your locker directly.

### A fixed list

List the actions in the config. They replace the defaults; they are not added
to them.

```toml
[power]
actions = [
    { label = "Lock",      command = "hyprlock" },
    { label = "Suspend",   command = "systemctl suspend" },
    { label = "Hibernate", command = "systemctl hibernate", confirm = true },
    { label = "Windows",   command = "systemctl reboot --boot-loader-entry=windows.conf", confirm = true },
    { label = "Shut down", command = "systemctl poweroff", confirm = true },
]
```

`confirm` is optional and defaults to `false`.

### A script

To build the menu at runtime, set `command`. It overrides `actions`.

```toml
[power]
command = "~/.config/risland/power.sh"
```

risland runs the command with `sh -c` each time the power button is clicked,
so the menu can change between clicks. The menu says "Loading…" until the
command finishes. The command prints the actions on standard output in one of
two formats.

**Lines.** One action per line: the label, a tab, the command, and optionally
another tab and the word `confirm`. Blank lines and lines without a tab are
skipped.

```sh
#!/bin/sh
# ~/.config/risland/power.sh  (chmod +x)
printf 'Lock\tloginctl lock-session\n'
printf 'Suspend\tsystemctl suspend\n'

# Only offer hibernate when there is swap to hibernate into.
if [ "$(swapon --noheadings | wc -l)" -gt 0 ]; then
    printf 'Hibernate\tsystemctl hibernate\tconfirm\n'
fi

# Offer the firmware setup only on UEFI machines.
if [ -d /sys/firmware/efi ]; then
    printf 'Reboot to firmware\tsystemctl reboot --firmware-setup\tconfirm\n'
fi

printf 'Restart\tsystemctl reboot\tconfirm\n'
printf 'Shut down\tsystemctl poweroff\tconfirm\n'
```

Use `printf` with `\t`, not `echo`: some shells' `echo` does not expand `\t`.

**JSON.** If the output starts with `[`, it is read as a JSON array of objects
with the same keys as the config:

```sh
#!/bin/sh
cat <<'JSON'
[
  { "label": "Lock", "command": "hyprlock" },
  { "label": "Shut down", "command": "systemctl poweroff", "confirm": true }
]
JSON
```

Rules for scripts:

- The script must finish within 5 seconds, or risland kills it.
- What the script writes to standard error shows up in risland's log.
- If the script fails to start, times out, prints invalid JSON or prints no
  actions, risland logs why and shows the default menu instead. A broken script
  never leaves you without a way to shut down.
- Commands, from the config or a script, run through `sh -c` in risland's
  environment. Pipes, `&&` and `$VARIABLES` work; a `~` only expands at the
  start of a word. Nothing shows a command's output, so send it to a file if
  you need to debug.
