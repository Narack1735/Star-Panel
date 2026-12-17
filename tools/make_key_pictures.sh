#!/usr/bin/env bash
# Make the deck's key pictures, in all five styles, from the 3D models.
#   tools/make_key_pictures.sh [name ...]      (default: all; about 25 minutes on a GPU)
# Needs Blender. Models: tools/blender/modern_icons.py. Renders are kept in target/modern-keys
# (raw: in colour, holo: see-through for Glass HUD); the plugin's files go to data/mfd*.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$PWD/target/modern-keys"; mkdir -p "$out/raw" "$out/holo"
for mode in raw holo; do
  flag=(); [ $mode = holo ] && flag=(--holo)
  blender -b -P tools/blender/modern_icons.py -- "$out/$mode" "${flag[@]}" "$@" 2>&1 | { grep -E '^\[done|^\w*Error' || true; }
done
python3 tools/blender/modern_icons_post.py "$out/raw" --plugin
python3 tools/blender/classic_styles_post.py "$out/raw" "$out/holo"
python3 tools/keys_to_webp.py
