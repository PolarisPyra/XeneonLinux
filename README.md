# XeneonLinux (Xeneon Edge)

A native Rust and Zed GPUI desktop utility for the Corsair XENEON EDGE on Linux, laid out like Corsair's iCUE device pane for the Edge's Dashboard LCD. It pairs DDC/CI display controls with a customizable widget screen drawn straight onto the Edge. Uses ddcutil with the CRX manufacturer and XENEON EDGE model filter. Intended for a single Edge. No root service, iCUE or firmware modifications.

## Install

```sh
git clone https://github.com/PolarisPyra/XeneonLinux.git
cd XeneonLinux
./install.sh
xeneonlinux
```


Touch drags on the Volume Faders widget claim the finger as an absolute drag, so a fader follows the finger from the first pixel and stops where it is released; short-lived audio streams (notification sounds, browser blips) are held back for a moment before they get a fader, and a failed audio poll keeps the values already on screen instead of blanking the mixer. Use the **Xeneon Edge** application in KDE or run `cargo run --locked`. XeneonLinux is the repository and package name; the installed app appears as Xeneon Edge. Run `./install.sh` to build the optimized release and install it under `~/.local/bin`. The launcher and hicolor icons go under `$XDG_DATA_HOME` (default `~/.local/share`). With `rsvg-convert` installed, the installer also renders extra icon sizes for KDE. Requires Rust 1.100.1 (pinned), GPUI Linux build dependencies, Vulkan, coreutils, libddcutil 2.2.6+ and ddcutil with user I²C access. Tested on CachyOS Plasma. The tray uses StatusNotifierItem; closing the control window hides it to the tray while the app and the Edge widget display keep running, and clicking the tray icon, choosing **Open Xeneon Edge**, or launching the app again brings the window back. Its menu can switch power or profile, and **Quit Xeneon Edge** exits the app and stops the widget display. Session lock detection uses loginctl and XDG_SESSION_ID. GPU metrics use nvidia-smi, media uses busctl and an MPRIS player.

## Controls

- Factory reset sends the monitor's own restore-defaults command over DDC/CI (VCP 04) and reloads the resulting settings. On the XENEON EDGE this restores brightness 95, contrast 50, sharpness 2, RGB gains 151/127/139 and the User 1 preset, along with the display's other OSD settings. `xeneonlinux reset` does the same from a terminal.
- The last values read from the Edge are cached in `~/.cache/xeneonlinux/display.json` (or `$XDG_CACHE_HOME/xeneonlinux/display.json`), so the window shows the full controls immediately on launch and refreshes them with one background DDC read. Slider edits made during that refresh are queued and kept.
- Drag a slider or use + and − to adjust the Edge immediately. The thumb follows the pointer continuously. Hardware writes use the latest value per slider, then check the final readings after a short pause. Presets apply immediately. Choose Custom to adjust RGB. Refresh after a DDC error to check the actual values. Saving is only needed for reusable profiles.
- Save Day, Night and Gaming snapshots in Profiles. Apply or select a saved quick profile to write it immediately. Tray actions use these same slots. Profiles and preferences live in `~/.config/xeneonlinux/settings.json` or `$XDG_CONFIG_HOME/xeneonlinux/settings.json`.
- Automation is off initially. Save Day and Night before enabling scheduling. The current slot applies on enable and startup, then changes at 07:00 and 21:00 local time. Lock automation requests standby on session lock and wakes on unlock. Keep one main window running, minimized if desired. Closing ends automation.
- Widgets is the main workspace. Pages hold widgets on the Edge's real 3×2 grid (2560×720 landscape or 720×2560 portrait). Drag a widget card from Create Widget onto the preview to place it: dropping onto empty space auto-fits up to the widget's default size without disturbing neighbors, and dropping onto part of a larger widget automatically shrinks that neighbor into its remaining cells (shown with a blue Resize badge) instead of deleting it, only showing Replace when a widget is completely covered. Click a widget to configure it, drag it to move it (shrinking larger neighbors or swapping when needed), or change its size across all 6 grid dimensions (`1×1`, `1×2`, `2×1`, `2×2`, `3×1`, `3×2`), automatically shrinking neighbors when they can still fit. The Edge shows whichever page you select, and never switches pages on its own.
- Rendering is event-driven and cheap: the window only repaints when data, hover, scroll or an edit actually changed, and hardware probing runs on background threads. Scrolling and dragging stay at the display's refresh rate.
- Standby and Wake update the button and screen immediately, then confirm the power state through an open DDC handle instead of waiting on separate ddcutil processes. Standby leaves the output in KDE's layout. Use Refresh after changing settings outside the app.

## Commands and shortcuts

Bind these commands in KDE System Settings → Keyboard → Shortcuts as desired.

```
xeneonlinux status
xeneonlinux toggle
xeneonlinux reset
xeneonlinux off
xeneonlinux on
xeneonlinux day
xeneonlinux night
xeneonlinux gaming
xeneonlinux widgets on
xeneonlinux widgets off
```

For per-game standby, use `xeneonlinux game COMMAND [ARGS...]`. For Steam launch options use `xeneonlinux game %command%` if Steam can find the binary on its PATH, or use the full path to the binary. The wrapper waits for the launched process and restores power if the display was on initially. If the wrapper is forcibly killed, use `xeneonlinux on`.

## Verification

Run `cargo clippy -- -D warnings` and `cargo build --release --locked`. Real hardware can be checked read-only with `xeneonlinux status`.

## Widget screen

The widget screen is on by default: launching XeneonLinux opens a fullscreen layer-shell surface on the Edge output that follows the layout live, and restarts it if it closes. Turn it off with **Widgets on Edge** in the toolbar or on the Screen Setup page. Edits in the window appear on the Edge immediately, and the display process keeps running if you close the control window. Turn it off to stop it. `xeneonlinux widgets on` and `xeneonlinux widgets off` do the same from a terminal.

All widget and control icons are bundled vector SVGs tinted with the active theme color, so they render crisply at every size on both the control window and the Edge.

Screen Setup holds the display mode (landscape or portrait), pages, and **Screens Personalization**: device background image, widget background, accent and text colors, and widget transparency.

| Widget | What it does |
|---|---|
| Image/Video | Shows an image or animated GIF, filled or fitted. |
| Gallery | Slideshow of every image in a folder. |
| iFrame | Pins a web address; tapping opens it in your browser. |
| YouTube Video | Shows the video thumbnail from a YouTube link; tapping opens it. |
| Twitch Chat | Live public chat for a channel, read anonymously over IRC. |
| Launch App | Launchers for installed desktop apps. |
| Sensor Chart | Plots CPU load or temperature, memory, GPU load/temperature/power, VRAM or NVMe temperature over time. |
| 2 Sensors | Two sensor gauges side by side. |
| Volume Control | Output volume plus a per-app mixer, using wpctl and pactl. |
| Volume Faders | Viper Mixer style mixer: dark chrome toolbar with title and now-playing transport (dedicated music players only, ignoring browsers and video players, with marquee scrolling for long titles/artists); flat channel columns with dividers, gradient headers, round power-style mute buttons, dB readout bands, and vertical faders with amber LED dot columns, recessed grooves, glossy fills, ribbed metallic caps and guide lines. Empty slots pad the bank, like Viper's Unassigned columns. Tap a fader to set its level, drag by touch or mouse, or tap the transport. It fills the whole Edge screen with no inset or rounded corners. |
| Media | Current MPRIS track with artwork, progress and playback buttons. |
| Notifications | Recent desktop notifications from the session bus. |
| Digital, Flip and Analog Clocks | Time, date, 12/24 hour and optional seconds. |
| Standby | One-tap display power button on the Edge touchscreen that puts the monitor into standby over DDC/CI. |
| AI Usage | Live Antigravity (`agy usage --json`) and Codex (`codex app-server --stdio` `account/rateLimits/read`) quota windows, reset countdowns, and available usage reset credits. |

The Edge's own system monitors, weather and web-based widgets (iCUE's HTML widget builder, SimHub, Stream Deck and similar) are not implemented: they need iCUE's Windows service, WebEngine or closed protocols. Embedded live video is not rendered either; Image/Video covers still images and animated GIFs, and YouTube shows the thumbnail.

The display process picks the monitor whose aspect ratio matches 2560:720. On Wayland it uses layer shell; on X11 it falls back to a fullscreen window.

## Touchscreen

The XENEON EDGE's 5-point touchscreen is a separate USB device from the display: a standard HID multi-touch digitizer (`27c0:0859`, "wch.cn TouchScreen") which Linux drives with its built-in `hid-multitouch` driver. No vendor driver or firmware change is needed.

GPUI's Linux backends do not subscribe to Wayland `wl_touch` events, so the Edge widget display reads the touchscreen's multi-touch evdev device directly and forwards each contact into GPUI's own touch gesture pipeline on the main thread. GPUI recognises taps and dispatches them as clicks to the widgets, so media buttons, volume bars, app launchers, iFrame/YouTube shortcuts and everything else respond to touch. Touches are mapped through the Edge output's rotation from KDE.

While the widget display is running it takes an exclusive grab (`EVIOCGRAB`) of the touchscreen, so the compositor does not also act on the same fingers; the grab is released when the widget display stops. The panel also exposes a companion mouse-emulation node (`... TouchScreen Mouse`) to the desktop; that node is grabbed along with the touch device, so touching the overlay never moves or shows the mouse pointer. A small pixel deadband absorbs finger drift so ordinary taps are not mistaken for drags, while real drags still start scrolling. All contacts reported by the panel (15 hardware slots, 5 simultaneous fingers) are decoded; GPUI's tap recogniser handles one active finger at a time.

Swipe left or right anywhere on the widget screen to go to the next or previous page. A swipe is mostly horizontal travel of at least 200 surface pixels; the shown page is saved to `settings.json`, so the control window follows it.

Control taps respond at once: the play/pause icon, volume bars and mute buttons update optimistically in the frame of the tap, while the command reaches the player or mixer. Live state polls on its own fast loop over a persistent D-Bus connection (media every 100 ms, volume every 400 ms), separate from the slower sensor loop, and any control action wakes the sampler immediately. Players are ranked Playing, then Paused, then Stopped, so an idle browser session does not hide a paused music player.

No firmware updates, undocumented vendor commands or input switching. The monitor advertises generic ports that may not exist on the device.
