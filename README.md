# TDMSee

TDMSee reads and visualizes National Instruments TDMS files on Windows, Linux and
macOS. It is a Rust port of the original SwiftUI app: a desktop viewer built with
[GPUI](https://www.gpui.rs) and a `tdmsee` command line tool. Both share one pure-Rust
TDMS reader.

- Group/channel browser with a wildcard channel filter
- Multi-channel selection, table and graph views
- Analysis tabs, each with its own channel selection and table/graph mode
- Per-channel metadata and statistics
- CSV export
- Multi-gigabyte files open immediately. The channel list and first samples appear at
  once, and the index fills in behind you, with sample counts shown as `~estimates` until
  it finishes.
- A read window anywhere in a channel (you set the start index and point count) costs
  the same at sample 0 or at sample 700,000,000.

## Project layout

| Path | What it is |
|---|---|
| `crates/tdms` | `tdmsee-core`, the TDMS reader library (imported as `tdms`) |
| `crates/tdmsee-cli` | `tdmsee`, the command line tool |
| `crates/tdmsee-gui` | `tdmsee-gui`, the desktop app |
| `testdata/` | Sample files used by the tests |
| `scripts/make_test_tdms.py` | Regenerates `testdata/TDMSee Test Coverage.tdms` |
| `packaging/` | Linux desktop entry and `.tdms` MIME type |

## Building

Install a current stable Rust toolchain (1.88 or newer) from <https://rustup.rs>, then:

```sh
cargo build --release            # builds the CLI and the app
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
- **Windows**: the MSVC toolchain (Visual Studio Build Tools with "Desktop development
  with C++").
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
workflow run (Actions → Build → the run → Artifacts): the Windows `.exe` files, a Linux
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
- **Windows**: the Visual Studio C++ build tools and Git for Windows (its `bash` runs
  some steps; the workflows put it ahead of the WSL `bash` on `PATH`).
- **macOS**: full Xcode (not just the command line tools) with its Metal toolchain, as
  GPUI compiles Metal shaders: install Xcode, then run
  `sudo xcode-select -s /Applications/Xcode.app` and
  `xcodebuild -downloadComponent MetalToolchain`. `xcrun -f metal` should then print a path.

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
- a file, the tag, or a commit new to GitHub contains one of the `PRIVATE_HOSTS`.

Set these up once in the Gitea repository (Settings › Actions):

| Kind | Name | Value |
|---|---|---|
| Secret | `GH_RELEASE_TOKEN` | a fine-grained GitHub token for this repository only, with Contents (and Workflows, for pushes that change `.github/workflows`) read and write |
| Variable | `PRIVATE_HOSTS` | names that must not reach GitHub, such as the Gitea server's host name and IP address, separated by spaces |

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

The next tag then publishes a signed, notarized `TDMSee-<version>-macos-arm64.zip`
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
NOTARY_PROFILE=tdmsee-notary scripts/macos-sign.sh target/release/bundle/osx/TDMSee.app
```

## Using TDMSee

### Opening a file

Click **Open** in the toolbar (⌘O on macOS, Ctrl+O elsewhere), drop a `.tdms` file on
the window, or pass a path on the command line. **Recent** (and File › Open Recent on
macOS) lists the last five files you opened. Entries survive quitting the app. If an
entry has been moved or deleted, TDMSee says so and drops it from the list, and Clear
Menu empties it.

Large files open immediately. TDMSee indexes only the beginning of the file up front and
fills in the rest in the background, so the channel list and the first samples appear at
once however big the log is.

### Choosing channels

Channels appear in the sidebar, grouped as they are in the file. Click one to add it to
the view, click again to remove it. Select All and Deselect All sit at the top of the
list.

The channel filter in the toolbar narrows the list. Plain text matches any channel
containing it. `*` and `?` act as wildcards: `CAN*` matches every channel whose name
starts with CAN, and `CH_?1` matches `CH_H1` and `CH_L1`.

A sample count with a leading `~`, such as `~1,200,000`, is an estimate taken from the
part of the file indexed so far. It becomes exact once the background pass finishes;
you do not need to wait for it.

### Table and graph

The **Table / Graph** control switches between a table of the selected channels and a
plot of them. String channels show their text and timestamps show
`yyyy-MM-dd HH:mm:ss.SSS` (UTC). Numbers show six decimals.

In the graph, the **Zoom** and **Pan** buttons choose what the pointer does on the
plot.

- **Zoom tool** (crosshair pointer):
  - Drag a rectangle to zoom into it.
  - Click to zoom in or out by 2× around the clicked point. The magnifier toggle next
    to the tool buttons chooses in or out; holding Alt (Option on macOS) while clicking
    does the opposite. Some Linux desktops reserve Alt+click for moving windows, so
    there use the toggle.
  - Scroll to zoom in and out around the pointer.
- **Pan tool** (hand pointer):
  - Drag to move the view in any direction.
  - Scroll to move along the x-axis.
- With either tool, holding ⌘ (macOS) or Ctrl while scrolling zooms around the pointer.
  Trackpad two-finger scrolling works the same way as a wheel, and on Windows a
  touchpad pinch zooms, since Windows reports pinches as Ctrl+scroll. GPUI does not
  yet deliver pinch gestures on macOS or Linux.
- **Zoom Axes** decides whether zooming changes only the x-axis or both axes.
- **Reset** (⌘0/Ctrl+0) returns to the whole read window. Zoom In (⌘=/Ctrl+=) and Zoom
  Out (⌘−/Ctrl+−) zoom around the centre.
- **Undo Zoom** (⌘Z/Ctrl+Z, or the ↶ button) steps back through zooms and pans, and
  **Redo Zoom** (⇧⌘Z/Ctrl+Shift+Z) steps forward again. A burst of scrolling counts as
  one step. The history is cleared when different channels are plotted.
- **Chart Style** draws each series as Line, Points, or Line + Points.
- **Cursor** turns on a readout that follows the pointer and shows each series'
  interpolated value.

The tool, zoom direction and Zoom Axes choice are remembered between launches.

### The read window

TDMSee never loads a whole channel at once. It reads a window, a start position and a
number of points, which you move with the bar along the bottom of the window.

The scrubber shows that window drawn to scale against the whole channel. Its width is
the share of the channel you are looking at and its position is where that slice sits.
Drag it to move, or click elsewhere on the track to centre it there. The file is only
re-read when you let go.

**Start** and **Points** take exact numbers. Press Return or click **Apply** (⌘Return /
Ctrl+Enter) to load them. The ⌃⌄ menu beside Points jumps to 1,000 / 10,000 / 100,000 /
1,000,000 points, or the whole channel, in one click.

⏮ and ⏭ jump to the start and end of the channel. ‹ and › (⌘[ and ⌘], or Ctrl+[ and
Ctrl+]) step back and forward by one window.

### Analysis tabs

Each tab keeps its own channel selection and table/graph choice, so you can compare
views of the same file side by side. **+** (⌘T/Ctrl+T) adds a tab. Double-click a tab,
or right-click it and choose Rename Tab, to rename it.

### Metadata and statistics

The inspector on the right (⌥⌘I / Ctrl+Alt+I toggles it) shows the file's properties
and, for each selected channel, its unit, type, sample count, sample rate, stored
properties, and the minimum, maximum, mean and standard deviation. The statistics are
computed over the samples currently loaded, meaning the read window, not the whole
channel.

### Exporting

**Export CSV** (⇧⌘E / Ctrl+Shift+E) writes the selected channels over the current read
window to a CSV file: an `Index` column, then one column per channel headed
`name [unit]`.

### Keyboard shortcuts

"Mod" is ⌘ on macOS and Ctrl on Windows and Linux.

| Shortcut | Action |
|---|---|
| Mod+O | Open a file |
| Mod+Shift+E | Export CSV |
| Mod+Return | Apply the typed read window |
| Mod+[ / Mod+] | Previous / next window |
| Mod+= / Mod+− / Mod+0 | Zoom in / out / reset (graph) |
| Mod+Z / Mod+Shift+Z | Undo / redo a zoom or pan (graph) |
| Mod+T | New analysis tab |
| Alt+Mod+I | Show or hide the inspector |
| Mod+Q | Quit |

## Command line

`tdmsee` offers the same views from a terminal. Channels are named `Group/Channel`, or
by bare name when that is unique. `--filter` selects channels with the app's filter
syntax and `--all-channels` selects every channel. Commands that read data use the same
read window as the app: `--start` (default 0) and `--points` (default 100,000), or
`--all` for whole channels.

```sh
tdmsee info data.tdms                    # size, groups, channel count, properties
tdmsee info data.tdms --json
tdmsee channels data.tdms -f 'CAN*'      # sidebar view: type, sample count, unit
tdmsee metadata data.tdms 'DUT1/VBatt'   # inspector view, with window statistics
tdmsee read data.tdms 'DUT1/VBatt' 'DUT2/VBatt' --start 1000 --points 20
tdmsee stats data.tdms --filter 'VBatt' --all
tdmsee export data.tdms -a -o out.csv    # all channels, current window, to CSV
tdmsee export data.tdms Temp -o -        # CSV to standard output
```

`info` and `channels` index the whole file so their counts are exact. `--quick` indexes
only the head of the file and prints estimates. Run `tdmsee help <command>` for every
option.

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
the port, both sample files were also compared value by value with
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
- The table shows timestamps as formatted text, as the Swift README described.
- CSV fields that contain commas, quotes or line breaks are quoted.
- Extended-precision values are converted rather than shown as 0.
- The graph has Zoom and Pan tools in place of drag-to-zoom plus scroll-to-pan, and
  pinch-to-zoom becomes Mod+scroll. The cursor readout follows the pointer as the
  Swift help page describes.
- Windows and Linux have no native menu bar in GPUI, so Open Recent and About are also
  in the toolbar there. Help opens this guide.
- iPad layouts, sandbox bookmarks and the Apple Help book are Apple-specific and were
  not carried over. Settings live in `settings.json` under the platform config
  directory (`~/Library/Application Support/TDMSee`, `%APPDATA%\TDMSee`, or
  `~/.config/TDMSee`).

## License

MIT. See `LICENSE`.
