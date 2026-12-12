# TDMSee

TDMSee opens National Instruments TDMS files on Windows, macOS and Linux, so you can
browse, plot and export your measurements without LabVIEW or DIAdem.

- See every group and channel, and search them by name
- View channels as a table or an interactive graph
- Check units, properties and statistics
- Export to CSV
- Open multi-gigabyte files immediately

There is also a [command line tool](#command-line), `tdmsee`.

## Installing

Download the file for your system from the
[latest release](https://github.com/bbergdoll/TDMSee-rs/releases/latest):

| System | File | To install |
|---|---|---|
| Windows | `…-windows-msvc.zip` | Unzip it and run `tdmsee-gui.exe` |
| macOS (Apple silicon) | `TDMSee-…-macos-arm64.zip` | Unzip it and move TDMSee to Applications |
| Debian, Ubuntu | `.deb` | `sudo apt install ./tdmsee-gui_*.deb` |
| Fedora, RHEL, openSUSE | `.rpm` | Install it with your package manager, such as `sudo dnf install ./tdmsee-*.rpm` |
| Other Linux | `…-linux-gnu.tar.gz` | Unpack it and run `tdmsee-gui` |

The Linux builds are for 64-bit Intel/AMD computers and need a Vulkan graphics driver.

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

### Moving through a long recording

TDMSee shows one part of a channel at a time. The bar along the bottom controls which:

- **Drag the slider** to move through the recording.
- **Start** and **Points** set the exact position and length. Click **Apply** to load
  them. The menu beside Points has common sizes and the whole channel.
- **‹** and **›** step back and forward. **⏮** and **⏭** jump to the start and end.

### Working with the graph

- **Zoom tool:** drag a rectangle to zoom into it, click to zoom in or out, or scroll.
  The magnifier button switches clicking between in and out.
- **Pan tool:** drag to move around, or scroll to move sideways.
- **Zoom Axes** sets whether zooming changes both axes or only the x-axis.
- **Undo Zoom** (↶) goes back a step, and **Reset** shows everything again.
- **Cursor** shows each channel's value under the pointer.
- **Chart Style** draws lines, points or both.

### Comparing views

Click **+** to add a tab. Each tab has its own channels and its own table or graph.
Double-click a tab to rename it.

### Properties and statistics

The inspector on the right shows the file's properties and each selected channel's unit,
sample rate, minimum, maximum, mean and standard deviation. Statistics cover only the
range being shown, not the whole channel.

### Good to know

- Times are shown in UTC.
- Scaling stored in the file's NI properties is applied only to raw DAQmx data. Other
  channels show the values as stored.

### Keyboard shortcuts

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

## Building and contributing

See the [developer guide](docs/DEVELOPMENT.md).

## License

MIT. See [LICENSE](LICENSE).
