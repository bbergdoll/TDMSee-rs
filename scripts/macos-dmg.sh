#!/usr/bin/env bash
# Package TDMSee.app as a disk image that opens to a window with the app, an arrow
# and a shortcut to Applications to drag it onto.
#
#     scripts/macos-dmg.sh target/release/bundle/osx/TDMSee.app dist/TDMSee.dmg
#
# Sign and notarize the app first (scripts/macos-sign.sh), so the copy in
# Applications also opens without a network connection, then sign and notarize the
# image the same way: scripts/macos-sign.sh dist/TDMSee.dmg.
#
# The window layout is written by dmgbuild (scripts/dmg-requirements.txt), without
# Finder, so it works on a runner with nobody logged in. It needs Python 3.11 or
# newer: `brew install python`, or set PYTHON to one. The background is
# crates/tdmsee-gui/assets/dmg/background.svg; see that file to change it.
set -euo pipefail

if [[ $# -ne 2 || ! -d "$1" ]]; then
    echo "usage: $0 path/to/TDMSee.app OUT.dmg" >&2
    exit 2
fi
app="$1"
out="$2"
name=$(basename "$app" .app)
root="$(cd "$(dirname "$0")/.." && pwd)"
assets="$root/crates/tdmsee-gui/assets/dmg"

python=""
# macOS's own python3 is too old, so also look where Homebrew installs one.
for candidate in ${PYTHON:-} python3 /opt/homebrew/bin/python3 /usr/local/bin/python3; do
    if command -v "$candidate" >/dev/null 2>&1 &&
        "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null; then
        python=$(command -v "$candidate")
        break
    fi
done
if [[ -z "$python" ]]; then
    echo "error: dmgbuild needs Python 3.11 or newer. Install it with: brew install python" >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Installing dmgbuild with $python ($("$python" --version))"
"$python" -m venv "$tmp/venv"
"$tmp/venv/bin/python" -m pip install --quiet --disable-pip-version-check \
    --require-hashes --only-binary :all: -r "$root/scripts/dmg-requirements.txt"

# One .tiff with both sizes, so the background is sharp on Retina screens.
tiffutil -cathidpicheck "$assets/background.png" "$assets/background@2x.png" \
    -out "$tmp/background.tiff"

mkdir -p "$(dirname "$out")"
rm -f "$out"
# The volume icon is the app's own, as rebuilt by scripts/macos-icon.sh.
"$tmp/venv/bin/python" -m dmgbuild -s "$root/scripts/dmg-settings.py" \
    -D app="$app" -D background="$tmp/background.tiff" \
    -D icon="$app/Contents/Resources/$name.icns" \
    "$name" "$out"
hdiutil verify "$out"
echo "Built $out"
