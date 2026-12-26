# Developing TDMSee

How to build, test, package and release TDMSee. To use the app, see the
[README](../README.md).

TDMSee is a Rust port of the original SwiftUI app. The desktop viewer is built with
[GPUI](https://www.gpui.rs), and it shares one pure-Rust TDMS reader with the `tdmsee`
command line tool.

- [Project layout](#project-layout)
- [Building](#building): [Linux packages](#linux-packages),
  [development builds](#development-builds), [CI runners](#ci-runners),
  [releases](#releases), [signing the macOS app](#signing-the-macos-app),
  [Microsoft Store](#microsoft-store)
- [The TDMS reader](#the-tdms-reader)
- [Testing](#testing)
- [Changes from the Swift app](#changes-from-the-swift-app)

## Project layout

| Path | What it is |
|---|---|
| `crates/tdms` | `tdmsee-core`, the TDMS reader library (imported as `tdms`) |
| `crates/tdmsee-cli` | `tdmsee`, the command line tool |
| `crates/tdmsee-gui` | `tdmsee-gui`, the desktop app |
| `testdata/` | Sample files used by the tests |
| `scripts/make_test_tdms.py` | Regenerates `testdata/TDMSee Test Coverage.tdms` |
| `scripts/make_sample_tdms.py` | Regenerates `testdata/Sample TDMS File.tdms` (made-up data) |
| `packaging/` | Linux desktop entry and `.tdms` MIME type, and the Microsoft Store package's manifest and icons |
| `scripts/` | Test data, macOS icon and signing, Microsoft Store packaging, and CI scripts |

## Building

Install a current stable Rust toolchain (1.100 or newer) from <https://rustup.rs>, then:

```sh
cargo build --release --workspace   # builds the CLI and the app
cargo run --release -p tdmsee-gui -- path/to/file.tdms
cargo run --release -p tdmsee-cli -- info path/to/file.tdms
```

The binaries end up in `target/release/` as `tdmsee` (CLI) and `tdmsee-gui` (app).
`cargo build` on its own builds only the reader and the CLI. Those need nothing beyond
Rust. The app needs a little more, depending on the platform:

- **macOS**: Xcode (for the Metal shader compiler). To build `TDMSee.app`, install
  cargo-bundle (0.12 or newer) and run it from the app's crate directory:

  ```sh
  cargo install cargo-bundle
  cd crates/tdmsee-gui && cargo bundle --release
  ```

  The app lands in `target/release/bundle/osx/TDMSee.app` and registers itself for
  `.tdms` files, so Finder can open them with it. The same command on Linux produces a
  `.deb` and an AppImage.

  Recent macOS draws a grey border around the icon cargo-bundle makes. Releases fix that
  with `scripts/macos-icon.sh`; to do the same for your own build, run this from the
  repository root, before signing:

  ```sh
  scripts/macos-icon.sh target/release/bundle/osx/TDMSee.app
  ```
- **Windows**: the MSVC toolchain (Visual Studio Build Tools with "Desktop development
  with C++"). `build.rs` embeds `assets/windows/tdmsee.ico` in the app. That file is made
  from `assets/icons/icon_512@2x.png`, so regenerate it when the artwork changes. Run
  `scripts/windows-icons.sh` (on macOS) then too, for the Microsoft Store icons.
- **Linux**: a Vulkan driver at runtime, and these development packages to build
  (Debian/Ubuntu names):

  ```sh
  sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
    libx11-xcb-dev libxcb-xkb-dev libfontconfig-dev libfreetype-dev
  ```

  On Fedora the equivalents are:

  ```sh
  sudo dnf install libxkbcommon-devel libxkbcommon-x11-devel wayland-devel \
    vulkan-loader-devel libxcb-devel fontconfig-devel freetype-devel
  ```

  `packaging/linux/tdmsee.desktop` adds TDMSee to the application menu.

### Linux packages

- **`.rpm`** (Fedora, RHEL, openSUSE): one `tdmsee` package with the app, the CLI, the
  menu entry, icons and the `.tdms` file type, built with
  [cargo-generate-rpm](https://github.com/cat-in-136/cargo-generate-rpm):

  ```sh
  cargo install cargo-generate-rpm
  cargo build --release -p tdmsee-gui -p tdmsee-cli
  cargo generate-rpm -p crates/tdmsee-gui
  sudo dnf install ./target/generate-rpm/tdmsee-*.rpm
  ```

  Have the `rpm` package installed when generating (it is on Fedora already) so the
  package's library dependencies come from rpm's own scanner. The package needs a glibc
  at least as new as the build machine's, so build on the oldest Fedora you target.
- **`.deb` and AppImage**: `cd crates/tdmsee-gui && cargo bundle --release`.

### Development builds

Every push to `main` (and every pull request) runs `.gitea/workflows/build.yml`, which
builds Windows, Linux and macOS (Apple silicon) and keeps the results as artifacts on the
workflow run (Actions → Build → the run → Artifacts): the Windows `.exe` files and a
test [Microsoft Store package](#microsoft-store), a Linux
tarball with both binaries, the menu entry and icon, and the macOS app (zipped) and CLI.
These builds are unsigned.

### CI runners

Development, CI and releases run on a Gitea server; GitHub gets the code and files of
each release. The jobs use Gitea runners in host mode, registered with these labels
(`self-hosted:host,Linux:host,X64:host` and so on): `[self-hosted, Linux, X64]`,
`[self-hosted, Windows, X64]` and `[self-hosted, macOS, ARM64]`. Each runner needs Git,
Node.js (24 or later, which runs the actions) and:

- **Linux** (Debian/Ubuntu): `curl` and `python3`. The C toolchain and GPUI build libraries are
  installed by `scripts/ci/install-linux-deps.sh` when missing, which needs passwordless
  `sudo` for the runner's user until they are all present. The Linux
  release binaries need a glibc at least as new as the runner's, so an older distribution
  makes them run on more systems.
- **Windows**: the Visual Studio C++ build tools with a Windows SDK (for `makeappx.exe`
  and `makepri.exe`), and Git for Windows (its `bash` runs
  some steps; the workflows put it ahead of the WSL `bash` on `PATH`).
- **macOS**: full Xcode (not just the command line tools), as GPUI compiles Metal
  shaders: install Xcode, then run `sudo xcode-select -s /Applications/Xcode.app`.
  Xcode's Metal toolchain is a separate download that goes missing when Xcode is
  updated, so `scripts/ci/install-metal-toolchain.sh` installs it when needed (about
  840 MB). To do it by hand, run `xcodebuild -downloadComponent MetalToolchain`;
  `xcrun metal --version` should then print a version. Releases also need Python
  3.11 or newer (`brew install python`), which lays out the disk image's window.

Rust is installed by the workflows (via rustup) if the runner does not have it.

### Releases

To release, set the version in the workspace `Cargo.toml` (the app's About box and
`tdmsee --version` read it), merge to `main`, then tag that commit with the same
version and push the tag:

```sh
git tag -a v0.1.2 origin/main -m "TDMSee 0.1.2"
git push origin v0.1.2
```

`.gitea/workflows/release.yml` then builds Linux (archive, `.deb` and `.rpm`), Windows
and macOS (Apple silicon). Once all of them have built, it publishes the release on
Gitea, pushes `main` (up to the tag) and the tag to GitHub, and publishes the same files
in a GitHub release. It stops if:

- the tag does not match the version in `Cargo.toml`, or is not on `main`;
- GitHub's `main` has commits that are not here. Nothing is ever force-pushed, so bring
  GitHub contributions into `main` here instead of merging them there;
- a file, the tag, or a commit new to GitHub contains one of the `PRIVATE_HOSTS`;
- a certificate was found but the macOS app or its disk image can't be signed and
  notarized.

All the workflows build with `scripts/ci/strip-build-paths.sh`, which keeps the runner's
folders and user name out of the binaries; Build and Release fail if any are left.
CI and Build keep compiled dependencies on each runner between runs, in a build folder
beside the runner's checkouts (`/Users/Shared/tdmsee-build` on macOS), which is emptied
when Rust changes or it passes 20 GB. Releases always build from scratch.

Set these up once in the Gitea repository (Settings › Actions):

| Kind | Name | Value |
|---|---|---|
| Secret | `GH_RELEASE_TOKEN` | a fine-grained GitHub token for this repository only, with Contents (and Workflows, for pushes that change `.github/workflows`) read and write |
| Secret | `PRIVATE_HOSTS` | names that must not reach GitHub, such as the Gitea server's host name and IP address, separated by spaces. A variable of the same name still works, but a secret keeps the names out of the run logs |

The templates in `.gitea/default_merge_message` keep Gitea from adding links to its pull
requests to merge commits.

### Signing the macOS app

Other Macs only open apps signed with an Apple **Developer ID** certificate and
notarized by Apple. Tagged releases do both on the self-hosted Mac runner, with the
certificate in its keychain. This takes an Apple Developer Program membership. Set up
the runner Mac once, logged in as the user the runner runs as:

1. **Certificate.** Install a **Developer ID Application** certificate: in Xcode,
   Settings › Accounts › your team › Manage Certificates › + › Developer ID
   Application. It then appears in Keychain Access under My Certificates.
2. **Let codesign use it without asking.** In Keychain Access, open the
   certificate's private key › Access Control, and add `/usr/bin/codesign`; or
   answer **Always Allow** the first time a release asks.
3. **Notarization profile.** Create an app-specific password at account.apple.com ›
   Sign-In and Security › App-Specific Passwords, look up your 10-character team ID
   at developer.apple.com › Account › Membership, and save them on the Mac:

   ```sh
   xcrun notarytool store-credentials tdmsee-notary \
     --apple-id you@example.com --team-id ABCDE12345 --password <app-specific password>
   ```

4. **Stay logged in.** The runner signs with your login keychain, which is only
   unlocked while you are logged in, so run the runner as a LaunchAgent for your user
   (not a system LaunchDaemon) and keep the session logged in.

The next tag then publishes a signed, notarized `TDMSee-<version>-macos-arm64.dmg`
and signs the `tdmsee` command line tool too. Without a certificate the macOS build is
still published, named `…-unsigned`, with a warning in the run.

Optional repository variables (Settings › Actions › Variables): `MACOS_SIGNING_IDENTITY` picks one certificate when the keychain holds
several (e.g. `Developer ID Application: Jane Doe (ABCDE12345)`), and `NOTARY_PROFILE`
names another profile than `tdmsee-notary`.

To sign from repository secrets instead (for example on a Mac that is not yours), add
these; they take precedence over the runner's keychain:

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATE_P12_BASE64` | the certificate exported from Keychain Access as `.p12`, then `base64 -i DeveloperID.p12 \| pbcopy` |
| `MACOS_CERTIFICATE_PASSWORD` | the `.p12` export password |
| `NOTARY_APPLE_ID` | your Apple ID email |
| `NOTARY_TEAM_ID` | the team ID |
| `NOTARY_PASSWORD` | the app-specific password |

To sign a build by hand on your Mac, with the same certificate and profile:

```sh
cd crates/tdmsee-gui && cargo bundle --release --format osx && cd ../..
scripts/macos-icon.sh target/release/bundle/osx/TDMSee.app
NOTARY_PROFILE=tdmsee-notary scripts/macos-sign.sh target/release/bundle/osx/TDMSee.app
scripts/macos-dmg.sh target/release/bundle/osx/TDMSee.app dist/TDMSee.dmg
NOTARY_PROFILE=tdmsee-notary scripts/macos-sign.sh dist/TDMSee.dmg
```

The disk image opens to a window with the app, an arrow and a shortcut to
Applications. Its background is `crates/tdmsee-gui/assets/dmg/background.svg`; after
changing it, render the PNGs beside it with
`cargo test -p tdmsee-gui dmg_background -- --ignored`.

### Microsoft Store

`scripts/windows-msix.ps1` packages the app and the `tdmsee` command as an MSIX, using the
manifest and icons in `packaging/windows`. It needs the Windows SDK. The package registers
TDMSee for `.tdms` files, and the Store signs it, so no certificate is needed.

To try it, build a test package on Windows:

```powershell
cargo build --release --workspace
scripts/windows-msix.ps1 -BinDir target/release -Output dist/TDMSee-test.msix
```

or download `TDMSee-test.msix` from a Build run. Windows 11 can install it unsigned, from
PowerShell run as administrator:

```powershell
Add-AppxPackage -Path dist/TDMSee-test.msix -AllowUnsigned
```

If Windows says the framework `Microsoft.VCLibs.140.00.UWPDesktop` is missing, install it
from the Visual Studio SDK folder first (`Microsoft SDKs\Windows Kits\10\ExtensionSDKs`).
The Store installs it by itself. Before submitting, open a `.tdms` file by double-clicking
it, run `tdmsee info` in a new terminal, check that settings survive a restart, uninstall,
and run the Windows App Certification Kit on the package.

To make the package for the Store, reserve the app name in Partner Center, then copy these
from its Product identity page to repository variables (Settings › Actions › Variables):

| Variable | Partner Center value |
|---|---|
| `MSIX_IDENTITY_NAME` | Package/Identity/Name |
| `MSIX_PUBLISHER` | Package/Identity/Publisher (starts with `CN=`) |
| `MSIX_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName |

Each release then keeps the package as the `microsoft-store` artifact of its workflow run,
to upload to Partner Center by hand. It is not attached to the public release, because an
unsigned package can't be installed. Without the variables this step is skipped.

The submission also asks for:

- **Privacy policy URL**: <https://github.com/bbergdoll/TDMSee-rs/blob/main/PRIVACY.md>.
  Keep `PRIVACY.md` true when the app starts to store or send something new.
- **Why it needs `runFullTrust`**: TDMSee is a desktop (Win32) app that opens and exports
  files the user chooses.

## The TDMS reader

`crates/tdms` implements the TDMS 2.0 format directly against a memory map of the file,
in two passes. It is a port of the Swift app's reader and keeps its design.

1. **Index pass.** Walks segment lead-ins and, where present, their object lists,
   skipping raw data using each lead-in's next-segment offset. It produces a shared
   *layout* per distinct object list plus one small record per segment, so any value's
   byte address is arithmetic rather than a search. Identical metadata blocks, which
   appended logs repeat forever, are recognised by hash and byte comparison and replayed
   instead of re-parsed. The walk is resumable: opening indexes a 16 MB head slice, and
   the rest is indexed on demand or in the background.
2. **Window read.** Resolves `[start, start + count)` to the chunks holding it and
   decodes only those bytes. If the window runs past what has been indexed, the index is
   extended first.

Supported: contiguous and interleaved data, big- and little-endian segments, multiple
segments and chunks, incremental and repeated object lists, "same as previous" raw data
indexes, all numeric types plus booleans, strings, timestamps, extended-precision and
complex values (plotted by their real part), short final chunks left by an interrupted
writer, and DAQmx format-changing and digital-line scalers with linear scaling.

Not applied: NI scaling properties on regular (non-DAQmx) channels. Raw stored values
are shown.

```rust
let mut reader = tdms::TdmsReader::open("data.tdms", &mut |_progress| {})?;
let file = reader.file_model();
let channel = file.find_channel(Some("DUT1"), "VBatt").unwrap();
let window = reader.read_channel(channel.id, 0, 100_000, &mut |_| {})?;
```

### Performance

These were measured in a Linux container on a 1.9 GB appended log (4 channels, 120,000
segments, 60 million samples per channel) with the file in the page cache. Reproduce
with `cargo run --release -p tdmsee-core --example bench -- file.tdms`.

| Step | Time |
|---|---|
| Open (head index), channel list with estimated counts | 2 ms |
| First 100,000-sample window | 0.6 ms |
| Complete index (exact counts) | 0.14 s |
| 100,000-sample window near the end | 0.6 ms |

The estimate after the head index was exact for this uniform log. A cold read of a large
file is bound by the disk, since the index pass touches every segment's lead-in.

## Testing

```sh
cargo test --workspace
```

The reader tests check every channel of `testdata/TDMSee Test Coverage.tdms` against
the values `scripts/make_test_tdms.py` wrote into it, and they build synthetic files for
crashed writers, appended logs, DAQmx data and objects that drop out of the list. During
the port, the coverage file and an earlier sample file were also compared value by value with
[npTDMS](https://github.com/adamreeve/npTDMS); they matched exactly.

## Changes from the Swift app

The Rust version keeps the Swift app's features and behaviour, with these differences:

- **Fixed:** the file object `/` was treated as a nameless group. That hid file
  properties and counted an extra group (the sample file has 2 groups, not 3).
- **Fixed:** a channel declared without data in an incremental segment kept counting
  toward that segment's chunk size, which shifted every channel after it.
- **Fixed:** DAQmx digital-line scalers are read with their actual 17-byte layout, and
  multi-buffer DAQmx data is laid out buffer by buffer.
- The graph decimates by keeping each pixel column's minimum and maximum instead of
  every n-th point, so narrow spikes stay visible at any zoom.
- The graph places each channel by its `wf_start_time` and `wf_start_offset` instead of
  starting them all at zero.
- The table shows timestamps as formatted text, as the Swift README described.
- Timestamps can be shown in local time. The reader keeps them as `Timestamp` values and
  they are formatted when displayed, so changing the zone reads nothing again.
- CSV fields that contain commas, quotes or line breaks are quoted.
- Extended-precision values are converted rather than shown as 0.
- The graph has Zoom and Pan tools in place of drag-to-zoom plus scroll-to-pan, and
  pinch-to-zoom becomes Mod+scroll. The cursor readout follows the pointer as the
  Swift help page describes.
- Windows and Linux have no native menu bar in GPUI, so Open Recent and About are also
  in the toolbar there. Help opens the README.
- iPad layouts, sandbox bookmarks and the Apple Help book are Apple-specific and were
  not carried over. Settings live in `settings.json` under the platform config
  directory (`~/Library/Application Support/TDMSee`, `%APPDATA%\TDMSee`, or
  `~/.config/TDMSee`).
