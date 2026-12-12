#!/usr/bin/env bash
# Install cargo-bundle with OpenSSL crates that support OpenSSL 4 (Ubuntu 26.10).
#
# The lockfile published with cargo-bundle 0.12.0 pins openssl-sys 0.9.113, which
# rejects OpenSSL 4. `cargo install cargo-bundle` uses that lockfile with or without
# --locked, so update the two crates in the package's source and install from there.
# Once a cargo-bundle release ships newer OpenSSL crates, replace this script with
# `cargo install cargo-bundle --locked`.

set -euo pipefail

version=0.12.0
sha256=47f8133ccb392b74f10af0c8097816e8f5d661cf46901e07fd26966dcaeb79e4

# Compile in the repository's target directory: /tmp is often a RAM disk that is too
# small for the build.
repo=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$repo/target"
build=$(mktemp -d "$repo/target/cargo-bundle.XXXXXX")
dir=$(mktemp -d)
trap 'rm -rf "$dir" "$build"' EXIT

curl -fsSL --retry 3 -o "$dir/cargo-bundle.crate" \
    "https://static.crates.io/crates/cargo-bundle/cargo-bundle-$version.crate"
echo "$sha256  $dir/cargo-bundle.crate" | sha256sum -c -
tar -xzf "$dir/cargo-bundle.crate" -C "$dir"

cd "$dir/cargo-bundle-$version"
cargo update -p openssl -p openssl-sys
cargo install --path . --locked --target-dir "$build"
