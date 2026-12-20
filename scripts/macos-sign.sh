#!/usr/bin/env bash
# Sign TDMSee for macOS with a Developer ID certificate, notarize it with Apple and
# staple the ticket, so it opens on other Macs without Gatekeeper warnings.
#
#     scripts/macos-sign.sh path/to/TDMSee.app [other binaries to sign...]
#     scripts/macos-sign.sh path/to/TDMSee.dmg
#
# The extra binaries (the tdmsee CLI, say) are signed and notarized along with the
# app. The app gets the notarization ticket stapled to it; bare binaries cannot
# hold one, so Gatekeeper checks those with Apple online on first launch.
# A disk image (see scripts/macos-dmg.sh) is signed, notarized and stapled on its
# own; sign the app inside it first.
#
# Signing identity: MACOS_SIGNING_IDENTITY, e.g. "Developer ID Application: Jane
# Doe (AB12CD34EF)". If unset, the first Developer ID Application identity in the
# keychain is used.
#
# Notarization, either:
#   NOTARY_PROFILE        a profile saved with `xcrun notarytool store-credentials`
#                         (convenient on your own Mac), or
#   NOTARY_APPLE_ID, NOTARY_TEAM_ID, NOTARY_PASSWORD
#                         an Apple ID, its team ID and an app-specific password
#                         (what the release workflow uses).
# Set SKIP_NOTARIZE=1 to only sign, e.g. to test the signature locally.

set -euo pipefail

app="${1:-}"
dmg=false
if [[ "$app" == *.dmg && -f "$app" && $# -eq 1 ]]; then
    dmg=true
elif [[ $# -lt 1 || ! -d "$app" ]]; then
    echo "usage: $0 path/to/TDMSee.app [other binaries...]" >&2
    echo "       $0 path/to/TDMSee.dmg" >&2
    exit 2
fi
shift
extras=("$@")
# ${extras[@]+...} keeps empty arrays working under set -u on macOS's bash 3.2.

identity="${MACOS_SIGNING_IDENTITY:-}"
if [[ -z "$identity" ]]; then
    identity=$(security find-identity -v -p codesigning |
        sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -n 1)
fi
if [[ -z "$identity" ]]; then
    echo "error: no Developer ID Application signing identity found." >&2
    echo "Install your certificate in the keychain or set MACOS_SIGNING_IDENTITY." >&2
    exit 1
fi
echo "Signing with: $identity"

# Hardened runtime and a secure timestamp are both required for notarization.
sign() {
    codesign --force --timestamp --options runtime --sign "$identity" "$1"
    codesign --verify --strict --verbose=2 "$1"
}

# What Gatekeeper will decide on another Mac.
assess() {
    if $dmg; then
        spctl --assess --type open --context context:primary-signature --verbose=2 "$app"
    else
        spctl --assess --type execute --verbose=2 "$app"
    fi
}

# codesign refuses bundles carrying Finder info or resource forks ("detritus not
# allowed"). iCloud Drive adds these to apps built in a synced folder such as
# ~/Documents, so strip all extended attributes first.
if $dmg; then
    # The hardened runtime is for code; an image only needs a timestamped signature.
    codesign --force --timestamp --sign "$identity" "$app"
    codesign --verify --strict --verbose=2 "$app"
else
    xattr -cr "$app" ${extras[@]+"${extras[@]}"}
    for binary in ${extras[@]+"${extras[@]}"}; do
        sign "$binary"
    done
    sign "$app"
fi

if [[ "${SKIP_NOTARIZE:-}" == "1" ]]; then
    echo "Signed; skipping notarization (SKIP_NOTARIZE=1)."
    exit 0
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    credentials=(--keychain-profile "$NOTARY_PROFILE")
elif [[ -n "${NOTARY_APPLE_ID:-}" && -n "${NOTARY_TEAM_ID:-}" && -n "${NOTARY_PASSWORD:-}" ]]; then
    credentials=(--apple-id "$NOTARY_APPLE_ID" --team-id "$NOTARY_TEAM_ID" --password "$NOTARY_PASSWORD")
else
    echo "error: no notarization credentials: set NOTARY_PROFILE, or NOTARY_APPLE_ID," >&2
    echo "NOTARY_TEAM_ID and NOTARY_PASSWORD (or SKIP_NOTARIZE=1 to only sign)." >&2
    exit 1
fi

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
if $dmg; then
    # A disk image is submitted as it is.
    upload="$app"
else
    # notarytool takes a zip; submit the app and the extra binaries together.
    upload="$staging/notarize.zip"
    mkdir "$staging/payload"
    ditto "$app" "$staging/payload/$(basename "$app")"
    for binary in ${extras[@]+"${extras[@]}"}; do
        cp "$binary" "$staging/payload/"
    done
    ditto -c -k --keepParent "$staging/payload" "$upload"
fi

echo "Submitting to Apple's notary service (this usually takes a few minutes)..."
xcrun notarytool submit "$upload" "${credentials[@]}" --wait \
    --output-format json | tee "$staging/result.json"
if ! grep -q '"status" *: *"Accepted"' "$staging/result.json"; then
    id=$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' "$staging/result.json" | head -n 1)
    echo "error: notarization was not accepted." >&2
    if [[ -n "$id" ]]; then
        xcrun notarytool log "$id" "${credentials[@]}" >&2 || true
    fi
    exit 1
fi

xcrun stapler staple "$app"
xcrun stapler validate "$app"
assess
echo "Signed, notarized and stapled: $app"
