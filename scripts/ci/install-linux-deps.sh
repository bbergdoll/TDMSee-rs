#!/usr/bin/env bash
# Install the system packages GPUI needs to build TDMSee on Debian/Ubuntu, plus any
# packages given as arguments. Packages already installed are skipped, so on a
# self-hosted runner apt (and sudo) only runs when something is missing.
#
#     scripts/ci/install-linux-deps.sh [extra-package...]

set -euo pipefail

packages=(
    libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev
    libx11-xcb-dev libxcb-xkb-dev libfontconfig-dev libfreetype-dev
    "$@"
)

missing=()
for package in "${packages[@]}"; do
    if ! dpkg-query -W -f='${Status}' "$package" 2>/dev/null | grep -q "install ok installed"; then
        missing+=("$package")
    fi
done

if [[ ${#missing[@]} -eq 0 ]]; then
    echo "All build dependencies are installed."
    exit 0
fi

echo "Installing: ${missing[*]}"
sudo apt-get update
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y "${missing[@]}"
