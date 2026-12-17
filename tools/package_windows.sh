#!/usr/bin/env bash
# Cross-compile star-panel.exe and put together the Star-Panel Windows package
# (dist/star-panel-windows.zip): the program, the map window, the OpenDeck plugin folder with
# icons, and a README. No install script and no map page: probably what Defender took for malware in 1.1.0.
# Needs the Rust Windows target (rustup target add x86_64-pc-windows-gnu) and mingw-w64.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
python3 -I tools/build_map.py   # the map page, for build.rs to pack
cargo build --locked --release --target x86_64-pc-windows-gnu
out="$here/dist/star-panel-windows"
rm -rf "$out" && mkdir -p "$out/data"
cp target/x86_64-pc-windows-gnu/release/star-panel.exe "$out/"
cp target/x86_64-pc-windows-gnu/release/star-panel-map.exe "$out/"   # the map window (WebView2)
# Microsoft's loader for it: this toolchain can't build it in, so it has to lie beside the program
loader=$(ls -t target/x86_64-pc-windows-gnu/release/build/webview2-com-sys/*/out/x64/WebView2Loader.dll target/x86_64-pc-windows-gnu/release/build/webview2-com-sys-*/out/x64/WebView2Loader.dll 2>/dev/null | head -1 || true)
[ -f "$loader" ] || { echo "WebView2Loader.dll not found in the build" >&2; exit 1; }
cp "$loader" "$out/WebView2Loader.dll"
cp packaging/WEBVIEW2-LICENCE.txt "$out/"
cp -r opendeck "$out/"
cp -r data/mfd "$out/data/"
for s in steel hud crt modern; do cp -r "data/mfd_$s" "$out/data/"; done
cp README.md "$out/README.txt"
cp LICENSE "$out/LICENSE.txt"
cat data/fonts/README.txt data/fonts/UFL.txt data/fonts/DEJAVU.txt > "$out/FONT-LICENCES.txt"
python3 -I tools/check_windows_dlls.py "$out"
(cd "$here/dist" && rm -f star-panel-windows.zip && python3 -c "import shutil; shutil.make_archive('star-panel-windows', 'zip', '.', 'star-panel-windows')")
echo "package: $here/dist/star-panel-windows.zip"
