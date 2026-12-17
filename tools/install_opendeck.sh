#!/usr/bin/env bash
# Install (or update) the Star-Panel OpenDeck plugin from this build (developer install).
# Run after `cargo build --release`, then restart OpenDeck so it picks the plugin up.
# The plugin keeps its internal ID (com.scforge.netmon): OpenDeck stores your placed keys under it.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
src="$here/opendeck/com.scforge.netmon.sdPlugin"
dest="${XDG_CONFIG_HOME:-$HOME/.config}/opendeck/plugins/com.scforge.netmon.sdPlugin"
bin="$here/target/release/star-panel"
[ -x "$bin" ] || { echo "build first: cargo build --release" >&2; exit 1; }
mkdir -p "$dest/bin"
cp -r "$src/." "$dest/"
# the key pictures in each deck style (WebP; a PNG of the same picture from before 1.0.0 goes)
for set in mfd mfd_steel mfd_hud mfd_crt mfd_modern; do
  [ -d "$here/data/$set" ] || continue
  mkdir -p "$dest/$set"
  for f in "$here/data/$set/"*.webp; do
    rm -f "$dest/$set/$(basename "$f" .webp).png"
    cp "$f" "$dest/$set/"
  done
done
install -m 755 "$bin" "$dest/bin/star-panel"
rm -f "$dest/bin/sc-netmon"                                       # the program's old name
rm -f "$dest/harvestable_map.html"                                # built into the program since 1.1.1
echo "installed to $dest"
# keys placed with the old single actions (removed from the plugin) move to the grouped ones;
# needs OpenDeck closed, otherwise the window's Deck builder offers it later
"$dest/bin/star-panel" --migrate-deck || echo "(close OpenDeck and use Deck > Move my old keys)"
echo "restart OpenDeck, then find the keys under the \"Star-Panel\" category"
