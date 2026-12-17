#!/usr/bin/env bash
# Install Xcode's Metal toolchain, which GPUI needs to compile its shaders, if it is
# missing. It is a separate download from Xcode (about 840 MB), and updating Xcode
# leaves it uninstalled.
#
# Run the compiler to find out: `xcrun -f metal` is no test, as it finds Xcode's
# placeholder even without the toolchain.

set -euo pipefail

if xcrun metal --version >/dev/null 2>&1; then
    echo "The Metal toolchain is installed."
    exit 0
fi

if ! xcodebuild -version; then
    echo "::error::GPUI needs full Xcode on this runner. Install Xcode, then run:" \
        "sudo xcode-select -s /Applications/Xcode.app"
    exit 1
fi

echo "Installing the Metal toolchain."
if ! xcodebuild -downloadComponent MetalToolchain || ! xcrun metal --version; then
    echo "::error::Could not install Xcode's Metal toolchain. On the runner Mac, run:" \
        "xcodebuild -downloadComponent MetalToolchain"
    exit 1
fi
