#!/usr/bin/env bash
# Put together the Star-Panel Linux package: dist/star-panel-linux-x86_64.tar.gz
# (program, map window, OpenDeck plugin with icons, installer, menu entry, README).
# The binaries are built in the Ubuntu 24.04 builder (tools/build_linux_compat.sh), so the package
# runs on Ubuntu 24.04 and newer; the build stops if anything needs a newer glibc than MAX_GLIBC.
# STAR_PANEL_HOST_BUILD=1 packages the host build (target/release) instead, without the check.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
MAX_GLIBC=2.39   # Ubuntu 24.04
python3 -I tools/build_map.py   # the map page, for build.rs to pack
if [ "${STAR_PANEL_HOST_BUILD:-0}" = 1 ]; then
    rel=target/release
else
    tools/build_linux_compat.sh
    rel=target/compat/release
fi
bin=$rel/star-panel
[ -x "$bin" ] || { echo "build first" >&2; exit 1; }
if [ "${STAR_PANEL_HOST_BUILD:-0}" != 1 ]; then
    for b in "$bin" "$rel/star-panel-map"; do
        v=$(objdump -T "$b" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -1)
        if [ "$(printf '%s\n%s\n' "$v" "$MAX_GLIBC" | sort -V | tail -1)" != "$MAX_GLIBC" ]; then
            echo "$b needs glibc $v, newer than $MAX_GLIBC (Ubuntu 24.04): not packaging it" >&2
            exit 1
        fi
    done
fi
name=star-panel-linux-x86_64
out="$here/dist/$name"
plugin="$out/opendeck/com.scforge.netmon.sdPlugin"
rm -rf "$out" && mkdir -p "$out/opendeck"
install -m 755 "$bin" "$out/star-panel"
[ -x "$rel/star-panel-map" ] && install -m 755 "$rel/star-panel-map" "$out/star-panel-map"   # the map window (needs WebKitGTK 4.1)
cp -r opendeck/com.scforge.netmon.sdPlugin "$out/opendeck/"
rm -rf "$plugin/bin" && mkdir -p "$plugin/bin"
mkdir -p "$plugin/mfd" && cp data/mfd/*.webp "$plugin/mfd/"
for s in steel hud crt modern; do mkdir -p "$plugin/mfd_$s" && cp data/mfd_$s/*.webp "$plugin/mfd_$s/"; done
install -m 755 packaging/linux/install.sh packaging/linux/uninstall.sh "$out/"
install -m 644 packaging/linux/star-panel.desktop packaging/linux/70-star-panel-uinput.rules "$out/"
mkdir -p "$out/icons" && install -m 644 packaging/linux/icons/*.png "$out/icons/"   # the app icon, 16-512 px
cp README.md "$out/README.txt"
cp LICENSE "$out/LICENSE.txt"
cat data/fonts/README.txt data/fonts/UFL.txt data/fonts/DEJAVU.txt > "$out/FONT-LICENCES.txt"
# the newest glibc symbol the program uses = the oldest glibc it runs on
objdump -T "$bin" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -1 > "$out/GLIBC_REQUIRED"
(cd "$here/dist" && rm -f "$name.tar.gz" && tar czf "$name.tar.gz" "$name")
echo "package: $here/dist/$name.tar.gz (needs glibc $(cat "$out/GLIBC_REQUIRED")+)"
