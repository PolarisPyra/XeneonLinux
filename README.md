# XeneonLinux (Xeneon Edge)

A native Rust and Zed GPUI desktop utility for the Corsair XENEON EDGE on Linux. Uses ddcutil with the CRX manufacturer and XENEON EDGE model filter. Intended for a single Edge. No root service, iCUE or firmware modifications.

## Install

```sh
git clone https://github.com/PolarisPyra/XeneonLinux.git
cd XeneonLinux
./install.sh
xeneonlinux
```


Use the **Xeneon Edge** application in KDE or run `cargo run --locked`. XeneonLinux is the repository and package name; the installed app appears as Xeneon Edge. Run `./install.sh` to build the optimized release and install it under `~/.local/bin`. The launcher and hicolor icons go under `$XDG_DATA_HOME` (default `~/.local/share`). With `rsvg-convert` installed, the installer also renders extra icon sizes for KDE. Requires Rust 1.100.1 (pinned), GPUI Linux build dependencies, Vulkan, coreutils, libddcutil 2.2.6+ and ddcutil with user I²C access. Tested on CachyOS Plasma. The tray uses StatusNotifierItem. Session lock detection uses loginctl and XDG_SESSION_ID. GPU metrics use nvidia-smi, media uses busctl and an MPRIS player.

## Controls

- Factory reset sends the monitor's own restore-defaults command over DDC/CI (VCP 04) and reloads the resulting settings. On the XENEON EDGE this restores brightness 95, contrast 50, sharpness 2, RGB gains 151/127/139 and the User 1 preset, along with the display's other OSD settings. `xeneonlinux reset` does the same from a terminal.
- The last values read from the Edge are cached in `~/.cache/xeneonlinux/display.json` (or `$XDG_CACHE_HOME/xeneonlinux/display.json`), so the window shows the full controls immediately on launch and refreshes them with one background DDC read. Slider edits made during that refresh are queued and kept.
- Drag a slider or use + and − to adjust the Edge immediately. The thumb follows the pointer continuously. Hardware writes use the latest value per slider, then check the final readings after a short pause. Presets apply immediately. Choose Custom to adjust RGB. Refresh after a DDC error to check the actual values. Saving is only needed for reusable profiles.
- Save Day, Night and Gaming snapshots in Profiles. Apply or select a saved quick profile to write it immediately. Tray actions use these same slots. Profiles and preferences live in `~/.config/xeneonlinux/settings.json` or `$XDG_CONFIG_HOME/xeneonlinux/settings.json`.
- Automation is off initially. Save Day and Night before enabling scheduling. The current slot applies on enable and startup, then changes at 07:00 and 21:00 local time. Lock automation requests standby on session lock and wakes on unlock. Keep one main window running, minimized if desired. Closing ends automation.
- Dashboard shows CPU, memory, NVIDIA utilization and temperature, clock and media controls. Toggle metrics using the buttons below. Right-click the launcher and choose Open Dashboard for a separate monitor window. Move it onto the Edge and choose Fullscreen. The separate dashboard runs no automation.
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
xeneonlinux dashboard
```

For per-game standby, use `xeneonlinux game COMMAND [ARGS...]`. For Steam launch options use `xeneonlinux game %command%` if Steam can find the binary on its PATH, or use the full path to the binary. The wrapper waits for the launched process and restores power if the display was on initially. If the wrapper is forcibly killed, use `xeneonlinux on`.

## Verification

Run `cargo test`, `cargo clippy -- -D warnings`, then `cargo build && bash tests/monitor.sh`. The shell test shadows ddcutil with a Python simulator and redirects configuration to a temporary directory. Real hardware can be checked read-only with `xeneonlinux status`.

No USB touch mapping, firmware updates, undocumented vendor commands or input switching. The monitor advertises generic ports that may not exist on the device.
