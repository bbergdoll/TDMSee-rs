<p align="center"><img src="crates/tdmsee-gui/assets/icons/icon_256.png" width="112" alt="TDMSee icon"></p>

<h1 align="center">TDMSee</h1>

<p align="center"><b>A fast, free viewer for National Instruments TDMS files.</b><br>
Browse, plot and export your measurements without LabVIEW or DIAdem, on Windows, macOS and Linux.</p>

<p align="center">
  <a href="https://github.com/bbergdoll/TDMSee-rs/releases/latest"><img src="https://img.shields.io/github/v/release/bbergdoll/TDMSee-rs?label=version&color=0d9488" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-x64-0d9488" alt="Windows x64">
  <img src="https://img.shields.io/badge/macOS-Apple%20silicon-0d9488" alt="macOS on Apple silicon">
  <img src="https://img.shields.io/badge/Linux-x64-0d9488" alt="Linux x64">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-0d9488" alt="MIT license"></a>
</p>

<p align="center"><img src=".github/assets/graph.jpg" alt="TDMSee plotting the air temperature of two weather stations, with each channel's properties and statistics in the inspector"></p>

<div align="center">

### Download

| System | File | To install |
| --- | --- | --- |
| **Windows** | `…-windows-msvc.zip` | Unzip it and run `tdmsee-gui.exe` |
| **macOS** (Apple silicon) | `TDMSee-…-macos-arm64.dmg` | Open it and drag TDMSee to Applications |
| **Debian, Ubuntu** | `.deb` | `sudo apt install ./tdmsee-gui_*.deb` |
| **Fedora, RHEL, openSUSE** | `.rpm` | `sudo dnf install ./tdmsee-*.rpm` |
| **Other Linux** | `…-linux-gnu.tar.gz` | Unpack it and run `tdmsee-gui` |

**[Get the latest release](https://github.com/bbergdoll/TDMSee-rs/releases/latest)** · [Command line tool](#command-line) · [Build from source](docs/DEVELOPMENT.md)

</div>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>2 ms</h3>to open a 1.9 GB log<br>and list its channels</td>
    <td align="center" width="25%"><h3>0.6 ms</h3>to read 100,000 samples<br><sub>at the start or the end</sub></td>
    <td align="center" width="25%"><h3>3</h3>platforms, one app<br><sub>Windows, macOS, Linux</sub></td>
    <td align="center" width="25%"><h3>0</h3>NI software needed<br><sub>free and open source</sub></td>
  </tr>
</table>

<p align="center"><sub>Timings from the reader's benchmark on a 60-million-sample log; <a href="docs/DEVELOPMENT.md#performance">how they were measured</a>.</sub></p>

## Why TDMSee

- **Big files open at once.** TDMSee reads the start of the file, shows the channel list
  and the first samples, and indexes the rest in the background while you work.
- **Anywhere in a channel costs the same.** Jumping to sample 700,000,000 is as quick
  as looking at sample 0, because only the part you're viewing is read.
- **Spikes don't disappear.** The graph keeps each pixel's minimum and maximum when it
  thins out data, so a single-sample glitch stays visible at any zoom.
- **It's yours.** No account, no license server and no telemetry ([privacy policy](PRIVACY.md)).
  A pure-Rust TDMS reader with a native, GPU-rendered interface built on
  [GPUI](https://www.gpui.rs).

## Features

<table>
  <tr>
    <td width="33%" valign="top"><img src=".github/assets/zoom.jpg" alt="A vibration channel zoomed in to under a second of data"><br><b>Zoom into any detail</b><br>Drag a rectangle, click or scroll to zoom, and undo a step at a time.</td>
    <td width="33%" valign="top"><img src=".github/assets/table.jpg" alt="Two temperature channels side by side in the table view"><br><b>Table view</b><br>The exact values of every selected channel, side by side.</td>
    <td width="33%" valign="top"><img src=".github/assets/filter.jpg" alt="The channel list filtered to wind speed channels with the wildcard *Wind*"><br><b>Wildcard filter</b><br>Narrow hundreds of channels down to the ones you need.</td>
  </tr>
</table>

- **Channel browser**: every group and channel, with a wildcard filter (`CAN*`, `LIN_?1`).
- **Table and graph**: zoom and pan tools, undo zoom, a value cursor, and line or point styles.
- **Analysis tabs**: each with its own channels and its own table or graph, to compare views side by side.
- **Inspector**: file and channel properties, units, sample rate, and min, max, mean and standard deviation.
- **CSV export** of the selected channels over the range you're viewing.
- **Wide format support**: interleaved and big-endian data, strings, timestamps,
  complex values, files cut short by a crashed writer, and DAQmx raw data with its scaling.
- **A command line tool**, `tdmsee`, for scripts and terminals.

## Using TDMSee

1. **Open a file.** Click **Open**, or drop a `.tdms` file on the window. **Recent**
   lists the last five files.
2. **Pick channels.** Click channels in the sidebar to add or remove them. To narrow the
   list, type in the channel filter: `*` stands for any text and `?` for any one
   character, so `CAN*` finds names starting with CAN.
3. **Choose Table or Graph.**
4. **Export.** **Export CSV** saves the selected channels, over the range being shown.

A count such as `~1,200,000` is an estimate. It becomes exact once TDMSee has finished
reading through the file in the background, and you can keep working meanwhile.

<details>
<summary><b>Moving through a long recording</b></summary>

TDMSee shows one part of a channel at a time. The bar along the bottom controls which:

- **Drag the slider** to move through the recording.
- **Start** and **Points** set the exact position and length. Click **Apply** to load
  them. The menu beside Points has common sizes and the whole channel.
- **‹** and **›** step back and forward. **⏮** and **⏭** jump to the start and end.

</details>

<details>
<summary><b>Working with the graph</b></summary>

- **Zoom tool:** drag a rectangle to zoom into it, click to zoom in or out, or scroll.
  The magnifier button switches clicking between in and out.
- **Pan tool:** drag to move around, or scroll to move sideways.
- **Zoom Axes** sets whether zooming changes both axes or only the x-axis.
- **Undo Zoom** (↶) goes back a step, and **Reset** shows everything again.
- **Cursor** shows each channel's value under the pointer.
- **Chart Style** draws lines, points or both.

Channels line up by when they were recorded, using the start time and offset stored in
the file. Zero is the start of the earliest channel shown. The legend marks a channel that
can't be lined up with the others because the file has no start time or sample rate for it.

</details>

<details>
<summary><b>Tabs, properties and statistics</b></summary>

Click **+** to add a tab. Each tab has its own channels and its own table or graph.
Double-click a tab to rename it.

The inspector on the right shows the file's properties and each selected channel's unit,
sample rate, minimum, maximum, mean and standard deviation. Statistics cover only the
range being shown, not the whole channel.

</details>

<details>
<summary><b>Keyboard shortcuts</b></summary>

On macOS, use ⌘ in place of Ctrl and Option in place of Alt.

| Shortcut | Action |
|---|---|
| Ctrl+O | Open a file |
| Ctrl+Shift+E | Export CSV |
| Ctrl+T | New tab |
| Ctrl+Enter | Apply Start and Points |
| Ctrl+[ / Ctrl+] | Step back / forward |
| Ctrl+= / Ctrl+− / Ctrl+0 | Zoom in / out / reset |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo zoom |
| Ctrl+scroll | Zoom around the pointer, with either tool |
| Ctrl+Alt+I | Show or hide the inspector |
| Ctrl+Q | Quit |

</details>

<details>
<summary><b>Showing times in the table</b></summary>

Click **Index** at the top of the table's first column to show each row's time instead:

- **Elapsed Time (s)** is the same time as on the graph, with zero at the start of the
  earliest channel shown.
- **Date and Time** is when the sample was taken, in the time zone chosen in the toolbar.
  The file has to store a start time for this.

A row is the same sample number in every channel. Channels with different sample rates or
start times took that sample at different times, so the table puts channels that match side
by side, each group with its own time column. To see what channels did at the same moment,
use the graph.

A group whose channels have no start time shows elapsed time, and one with no sample rate
shows the index. CSV export always writes the index.

</details>

## Command line

`tdmsee` does the same from a terminal. It comes with the Windows `.zip`, the `.rpm` and
the Linux `.tar.gz`. For macOS, download `tdmsee-…-apple-darwin.tar.gz`. The `.deb` has
only the app.

```sh
tdmsee info data.tdms                        # size, groups, properties
tdmsee channels data.tdms -f 'CAN*'          # list channels
tdmsee read data.tdms 'DUT1/VBatt' --start 1000 --points 20
tdmsee stats data.tdms --filter 'VBatt' --all
tdmsee export data.tdms --all-channels --all -o out.csv
```

Name channels as `Group/Channel`. Commands that read data use the first 100,000 points
unless you give `--start` and `--points`, or `--all` for everything. Run
`tdmsee help <command>` for all the options.

## FAQ

<details>
<summary><b>Does it change my data or apply NI scaling?</b></summary>

TDMSee only reads files; it never writes to them. Scaling stored in the file's NI
properties is applied to raw DAQmx data. Other channels show the values as stored.

</details>

<details>
<summary><b>What time zone are timestamps in?</b></summary>

UTC by default, shown as `yyyy-MM-dd HH:mm:ss.SSS`. To see them in your computer's time
zone, choose **Local Time** from the time zone menu in the toolbar. Local times end in
their UTC offset, such as `-05:00`. The choice also applies to CSV export, and `tdmsee`
does the same with `--local-time`.

TDMS files store times in UTC and don't record the time zone they were made in, so
TDMSee can't show that one.

</details>

<details>
<summary><b>Do the statistics cover the whole channel?</b></summary>

No, only the range being shown. Set **Points** to the whole channel (from the menu
beside it) to get statistics for all of it.

</details>

<details>
<summary><b>What do I need to run it on Linux?</b></summary>

A 64-bit Intel/AMD computer and a Vulkan graphics driver. Most desktops have one already.

</details>

<details>
<summary><b>Can I use the reader in my own Rust program?</b></summary>

Yes. The reader is the `tdmsee-core` crate in [`crates/tdms`](crates/tdms), with no
dependencies on the app. The [developer guide](docs/DEVELOPMENT.md#the-tdms-reader)
describes how it works.

</details>

## Building and contributing

You need Rust (from [rustup.rs](https://rustup.rs)); the app also needs Xcode on macOS,
the MSVC build tools on Windows, or a few development packages on Linux.

```sh
cargo run --release -p tdmsee-gui -- path/to/file.tdms   # the app
cargo test --workspace                                    # tests
```

The [developer guide](docs/DEVELOPMENT.md) covers the platform requirements, packaging,
releases, macOS signing and how the TDMS reader works.

## Acknowledgements

TDMSee is a Rust port of the original SwiftUI app. Its interface is built on
[GPUI](https://www.gpui.rs), the UI framework of the Zed editor, and its reader was
checked value by value against [npTDMS](https://github.com/adamreeve/npTDMS).

## License

[MIT](LICENSE).
