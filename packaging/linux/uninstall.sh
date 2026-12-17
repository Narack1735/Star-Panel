#!/usr/bin/env bash
# Remove Star-Panel (program, command, menu entry, icon, OpenDeck plugin), and anything left from
# its old name (SC NetMon). Your settings and saved sessions are kept; the last lines say where,
# in case you want to delete them too.
set -euo pipefail
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
for n in star-panel sc-netmon; do
    rm -f "$HOME/.local/bin/$n" "$data/applications/$n.desktop" "$data/icons/hicolor/"*/apps/"$n.png"
    rm -f "$data/$n/$n" "$data/$n/$n-map" "$data/$n/harvestable_map.html"
done
rm -rf "$data/star-panel/opendeck" "$data/star-panel/data"   # downloaded game data
rm -rf "$data/star-panel/voice"                                # the downloaded speech engine
rm -rf "$config/opendeck/plugins/com.scforge.netmon.sdPlugin"
echo "Star-Panel removed."
echo "Kept: settings in $config/star-panel, sessions in $data/star-panel/sessions, cache in ${XDG_CACHE_HOME:-$HOME/.cache}/star-panel"
echo "(an old udev rule, if you added one: /etc/udev/rules.d/70-star-panel-uinput.rules or 70-sc-netmon-uinput.rules)"
