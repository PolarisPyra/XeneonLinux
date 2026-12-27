#!/usr/bin/bash
set -eu
cd "$(dirname "$0")"
cargo build --release --locked
bin="$HOME/.local/bin/xeneonlinux"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
desktop="$data/applications/xeneonlinux.desktop"
theme="$data/icons/hicolor"
install -Dm644 assets/xeneonlinux.svg "$theme/scalable/apps/xeneonlinux.svg"
install -Dm644 assets/xeneonlinux.png "$theme/128x128/apps/xeneonlinux.png"
if command -v rsvg-convert >/dev/null; then
    for size in 16 22 24 32 48 64 96 256 512; do
        dir="$theme/${size}x${size}/apps"
        mkdir -p "$dir"
        rsvg-convert -w "$size" assets/xeneonlinux.svg -o "$dir/xeneonlinux.png"
    done
fi
mkdir -p "$(dirname "$bin")" "$(dirname "$desktop")"
install -m755 target/release/xeneonlinux "$bin.new"
mv "$bin.new" "$bin"
cat > "$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Xeneon Edge
Comment=Control the Corsair XENEON EDGE touchscreen
Exec="$bin"
Icon=xeneonlinux
StartupWMClass=xeneonlinux
Terminal=false
Categories=Utility;
Keywords=Corsair;Xeneon;iCUE;Monitor;
Actions=Dashboard;Toggle;

[Desktop Action Dashboard]
Name=Open Dashboard
Exec="$bin" dashboard

[Desktop Action Toggle]
Name=Toggle Power
Exec="$bin" toggle
DESKTOP
# Upgrade the old launcher only when it belongs to this installation.
legacy="$data/applications/edge-control.desktop"
if [[ -f "$legacy" ]] && grep -Fxq 'Name=Edge Control' "$legacy" && grep -Fxq "Exec=\"$HOME/.local/bin/edge-control\"" "$legacy"; then
    rm "$legacy"
fi
# Remove the old command alias; xeneonlinux is the only entry point.
legacy_bin="$HOME/.local/bin/edge-control"
if [[ -L "$legacy_bin" && "$(readlink "$legacy_bin")" == xeneonlinux ]]; then
    rm -f "$legacy_bin"
fi
# Drop icon files from the old application name so nothing can resolve a stale copy.
for old in "$theme"/*/apps/edge-control.{png,svg}; do
    [[ -f "$old" ]] && rm -f "$old"
done
# Remove the early standalone power shortcut; the full app now provides power control.
early="$data/applications/xeneon-power.desktop"
if [[ -f "$early" ]] && grep -Fxq 'Name=XENEON EDGE Power' "$early" && grep -Fxq "Exec=$HOME/.local/bin/xeneon --notify toggle" "$early"; then
    rm "$early"
fi
early_cli="$HOME/.local/bin/xeneon"
if [[ -f "$early_cli" ]] && grep -Fq 'Usage: xeneon [on|off|toggle|status]' "$early_cli"; then
    rm "$early_cli"
fi
config="${XDG_CONFIG_HOME:-$HOME/.config}"
if [[ -f "$config/edge-control/settings.json" && ! -e "$config/xeneonlinux/settings.json" ]]; then
    install -Dm600 "$config/edge-control/settings.json" "$config/xeneonlinux/settings.json"
fi
if command -v gtk-update-icon-cache >/dev/null; then gtk-update-icon-cache -qtf "$theme"; fi
if command -v update-desktop-database >/dev/null; then update-desktop-database "$data/applications"; fi
if command -v kbuildsycoca6 >/dev/null; then kbuildsycoca6; fi
# Notify already-running Plasma panels after refreshing the icon files.
if [[ -n "${KDE_FULL_SESSION:-}" && -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && command -v dbus-send >/dev/null; then
    # KF6 KIconLoader::emitChange(KIconLoader::Panel)
    dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:4 ||
        echo "Could not refresh Plasma panel icons" >&2
fi
