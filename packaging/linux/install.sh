#!/usr/bin/env bash
# Star-Panel installer for Linux (per user, no root needed).
#
#   ./install.sh
#
# Installs the program to ~/.local/share/star-panel, a "star-panel" command in ~/.local/bin,
# an application-menu entry with an icon, and (if OpenDeck is set up) the OpenDeck plugin.
# An earlier install under the old name (SC NetMon, "sc-netmon") is replaced; your settings move
# to the new folders the first time Star-Panel starts.
# Run ./uninstall.sh to remove it again.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
app="$data/star-panel"
bin="$HOME/.local/bin"

# glibc check: the program needs the version it was built against
need="$(cat "$here/GLIBC_REQUIRED" 2>/dev/null || echo 0)"
have="$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+$' || echo 0)"
if [ "$need" != 0 ] && [ "$(printf '%s\n%s\n' "$need" "$have" | sort -V | head -1)" != "$need" ]; then
    echo "This build needs glibc $need or newer; this system has $have." >&2
    echo "Ask for a build made for older systems, or build from source (see README.txt)." >&2
    exit 1
fi

cat <<'NOTE'
Star-Panel shows what Star Citizen reports (in its window, on a Stream Deck, optionally on a phone),
reads your keybindings, and asks the game to do an action only when you press a key, say a command
or tap a button: never by itself. It shows only what the game's telemetry and logs give it. Game data
stays on this PC unless you turn on the phone dashboard or a second PC, on your own network. No
account, adverts or tracking. Support and privacy contact: https://github.com/Narack1735/Star-Panel/issues
Star-Panel is unofficial and independent. It is neither endorsed nor supported by Roberts Space
Industries or Cloud Imperium Games.

NOTE
echo "Installing Star-Panel..."
# an install under the old name: its command, menu entry and icon go; its folders (settings,
# sessions, cache) move to the new name, before this install creates the new program folder
rm -f "$bin/sc-netmon" "$data/applications/sc-netmon.desktop" "$data/icons/hicolor/256x256/apps/sc-netmon.png"
cache="${XDG_CACHE_HOME:-$HOME/.cache}"
for d in "$data" "$config" "$cache"; do
    if [ -d "$d/sc-netmon" ] && [ ! -e "$d/star-panel" ]; then
        mv "$d/sc-netmon" "$d/star-panel" && echo "  moved $d/sc-netmon -> $d/star-panel"
    fi
done
rm -f "$app/sc-netmon" "$app/sc-netmon-map"                       # old program files
mkdir -p "$app" "$bin" "$data/applications"
install -m 755 "$here/star-panel" "$app/star-panel"
# the harvestable map window: needs the WebKitGTK 4.1 library (libwebkit2gtk-4.1-0); without it
# the map opens in your browser instead
[ -f "$here/star-panel-map" ] && install -m 755 "$here/star-panel-map" "$app/star-panel-map"
rm -f "$app/harvestable_map.html"                                 # built in since 1.1.1
# a copy of the plugin, so the window can renew the one in OpenDeck later
rm -rf "$app/opendeck" && mkdir -p "$app/opendeck" && cp -r "$here/opendeck/." "$app/opendeck/"
ln -sf "$app/star-panel" "$bin/star-panel"
# the app icon at every standard size (menus, docks and task switchers pick the size they need)
for n in 16 24 32 48 64 128 256 512; do
    mkdir -p "$data/icons/hicolor/${n}x${n}/apps"
    install -m 644 "$here/icons/$n.png" "$data/icons/hicolor/${n}x${n}/apps/star-panel.png"
done
sed "s|@EXEC@|$app/star-panel|" "$here/star-panel.desktop" > "$data/applications/star-panel.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$data/icons/hicolor" >/dev/null 2>&1 || true
echo "  program:      $app/star-panel"
# the map window's library: present on most desktops; say how to add it if it's missing
# (not grep -q: it stops reading early, and pipefail takes that for "not found")
if [ -f "$app/star-panel-map" ] && ! ldconfig -p 2>/dev/null | grep 'libwebkit2gtk-4.1.so.0' >/dev/null; then
    echo "  map window:   needs WebKitGTK 4.1 (until then the map opens in your browser):"
    echo "                sudo apt install libwebkit2gtk-4.1-0"
fi
echo "  command:      star-panel   (in $bin)"
echo "  menu entry:   Star-Panel"

# voice control: its speech engine is a download of its own, for those who want it (the Voice page in
# the window offers it too). Asked only in a terminal, and only if it isn't there yet.
if ! ls "$app"/voice/vosk-linux*/libvosk.so "$app"/voice/vosk-model*/am/final.mdl >/dev/null 2>&1; then
    if [ -t 0 ] && [ -t 1 ]; then
        echo
        read -r -p "Download voice control too? Say a command and it presses your key (49 MB, speech engine Vosk) [y/N] " want || want=n
        case "$want" in
            [yY]*) "$app/star-panel" --get-voice || echo "  Not downloaded. You can get it later: Star-Panel > Options > Voice control." ;;
            *) echo "  voice control: skipped. You can get it later: Star-Panel > Options > Voice control." ;;
        esac
        echo
    else
        echo "  voice control: not downloaded. Get it in the window: Star-Panel > Options > Voice control."
    fi
fi

# OpenDeck plugin (its folder keeps the internal ID com.scforge.netmon: OpenDeck stores your
# placed keys under it)
if [ -d "$config/opendeck" ]; then
    dest="$config/opendeck/plugins/com.scforge.netmon.sdPlugin"
    mkdir -p "$dest/bin"
    cp -r "$here/opendeck/com.scforge.netmon.sdPlugin/." "$dest/"
    install -m 755 "$here/star-panel" "$dest/bin/star-panel"
    rm -f "$dest/bin/sc-netmon"
    rm -f "$dest/harvestable_map.html"                            # built in since 1.1.1
    echo "  OpenDeck plugin: $dest  (restart OpenDeck; the keys are under \"Star-Panel\")"
else
    echo "  OpenDeck not found (no $config/opendeck): plugin skipped. Install OpenDeck, run it once, then run ./install.sh again."
fi

# key presses need write access to /dev/uinput
if [ ! -w /dev/uinput ]; then
    echo
    echo "Deck key presses need access to /dev/uinput, which this user doesn't have yet."
    echo "To allow it (once, needs your password):"
    echo "    sudo cp \"$here/70-star-panel-uinput.rules\" /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger"
    echo "then log out and back in. Everything else works without it."
fi
case ":$PATH:" in *":$bin:"*) ;; *) echo; echo "Note: $bin isn't on your PATH; the menu entry works anyway." ;; esac
echo
echo "Done. Start it from the application menu or run: star-panel --app"
