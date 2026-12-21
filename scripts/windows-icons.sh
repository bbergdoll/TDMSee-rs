#!/usr/bin/env bash
# Regenerate the Microsoft Store package's icons from the app icon. Run on macOS when
# the artwork changes.
#
#     scripts/windows-icons.sh

set -euo pipefail
cd "$(dirname "$0")/.."

source=crates/tdmsee-gui/assets/icons/icon_512@2x.png
out=packaging/windows/Assets
mkdir -p "$out"

icon() { sips -s format png -z "$1" "$1" "$source" --out "$out/$2.png" >/dev/null; }

icon 50 StoreLogo
icon 100 StoreLogo.scale-200
icon 150 Square150x150Logo
icon 300 Square150x150Logo.scale-200
icon 44 Square44x44Logo
icon 88 Square44x44Logo.scale-200
# The taskbar and Explorer use these; "unplated" means without a coloured square behind.
for size in 16 24 32 48 256; do
    icon "$size" "Square44x44Logo.targetsize-${size}_altform-unplated"
    icon "$size" "Square44x44Logo.targetsize-${size}_altform-lightunplated"
done
echo "Wrote $out"
