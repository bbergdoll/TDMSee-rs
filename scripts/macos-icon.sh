#!/usr/bin/env bash
# Rebuild TDMSee.app's icon from the 256, 512 and 1024 px images only.
#
#     scripts/macos-icon.sh path/to/TDMSee.app
#
# cargo-bundle also puts the 32 and 128 px images in the .icns, and recent macOS
# draws those on a light grey plate, which looks like a border. Without them macOS
# scales the larger images down, with no plate. The small images stay in Cargo.toml
# because the Linux packages use the same list.
#
# Run this before signing: changing the icon afterwards breaks the signature.

set -euo pipefail

if [[ $# -ne 1 || ! -d "$1" ]]; then
    echo "usage: $0 path/to/TDMSee.app" >&2
    exit 2
fi
icns="$1/Contents/Resources/TDMSee.icns"
if [[ ! -f "$icns" ]]; then
    echo "error: $icns not found; has the bundle's icon been renamed?" >&2
    exit 1
fi

icons=$(cd "$(dirname "$0")/../crates/tdmsee-gui/assets/icons" && pwd)
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
iconset="$staging/TDMSee.iconset"
mkdir "$iconset"
cp "$icons/icon_256.png" "$iconset/icon_256x256.png"
cp "$icons/icon_512.png" "$iconset/icon_512x512.png"
cp "$icons/icon_512@2x.png" "$iconset/icon_512x512@2x.png"
iconutil --convert icns --output "$icns" "$iconset"
echo "Rebuilt $icns"
