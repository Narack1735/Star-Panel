#!/usr/bin/env bash
# Build the Linux binaries inside the Ubuntu 24.04 builder (glibc 2.39), so the Linux package runs
# on Ubuntu 24.04 and newer. Output: target/compat/release/star-panel and star-panel-map.
#   tools/build_linux_compat.sh            (makes the builder image first if it's missing)
# Needs podman. The host build (target/release) is left alone; the Rust crates are cached in
# ~/.cache/star-panel-builder so later builds don't download them again.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
image=star-panel-builder:24.04
command -v podman >/dev/null || { echo "podman is needed for the 24.04 build" >&2; exit 1; }
if ! podman image exists "$image"; then
    echo "making the builder image $image (one time)..."
    podman build -t "$image" "$here/packaging/linux/builder"
fi
cache="${XDG_CACHE_HOME:-$HOME/.cache}/star-panel-builder"
mkdir -p "$cache/registry" "$cache/git"
podman run --rm --userns=keep-id \
    -v "$here:/src:Z" \
    -v "$cache/registry:/opt/cargo/registry:Z" \
    -v "$cache/git:/opt/cargo/git:Z" \
    -e CARGO_TARGET_DIR=/src/target/compat \
    "$image" cargo build --release --bins
for b in star-panel star-panel-map; do
    v=$(objdump -T "$here/target/compat/release/$b" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -1)
    echo "built target/compat/release/$b (newest glibc symbol: $v)"
done
