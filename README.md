# TDMSee

TDMSee is a macOS/iOS SwiftUI application for reading and visualizing National Instruments TDMS files. This was developed primarily to learn about Xcode and AI-assisted development.

TDMS parsing is done by TDMSee's own pure-Swift reader (`src/TDMSSwiftReader.swift`) — no third-party dependencies and nothing to build before opening the Xcode project. The app provides:

- TDMS file open/import
- Group/channel browser
- Multi-channel selection
- Table and graph views
- Per-channel metadata and statistics
- CSV export
- In-app analysis tabs (each tab keeps its own channel selection and table/graph mode)
- Multi-gigabyte files open immediately: the channel list and the first samples appear
  at once and the index fills in behind you, with sample counts shown as `~estimates`
  until it finishes
- A read window anywhere in a channel — the start index and point count are yours to set —
  costs the same whether it sits at the beginning or 700 million samples in

## Project Layout

- `src/` SwiftUI app source
  - `TDMSSwiftReader.swift` the TDMS parser and index
  - `TDMSReader.swift` the reader protocol, its factory, and a mock reader for UI work
  - `TDMSViewModel.swift` file/channel state; the rest of `src/` is views
- `TDMSee.xcodeproj/` Xcode project

`.tdms` and `.tdms_index` files are gitignored — test data tends to be far too large to
commit.

## Build Requirements

- Xcode with Swift support
- macOS target for full desktop file workflow

There are no third-party dependencies and no pre-build step. There is one piece of
local setup, because the repository deliberately carries nobody's Apple Developer
Team ID — otherwise every clone would try to sign as its author:

```sh
cp Config/Local.xcconfig.template Config/Local.xcconfig
```

Then put your own team ID in `LOCAL_DEVELOPMENT_TEAM`. Xcode shows it under
Settings > Accounts > your Apple ID > Manage Certificates; it is also on
developer.apple.com under Membership details. `Config/Local.xcconfig` is gitignored,
so your team ID stays on your machine.

`Config/Shared.xcconfig` pulls that file in with an optional include, so the project
still opens without it — Xcode simply asks you to choose a signing team, as it would
for any new project.

With that in place: open `TDMSee.xcodeproj`, build, run.

## The TDMS reader

`src/TDMSSwiftReader.swift` implements the TDMS 2.0 on-disk format directly against a
memory map of the file, in two passes:

1. **Index pass** (`readMetadata`). Walks segment lead-ins and, where present, their
   object lists, skipping raw data using the lead-in's next-segment offset. It produces a
   shared *layout* per distinct object list plus one small record per segment, so any
   value's byte address is arithmetic rather than a search. The walk is *resumable*:
   opening indexes only a head slice, and the rest is filled in on demand and in the
   background (see Performance below).
2. **Window read** (`readChannelData`). Resolves the requested `[start, start+count)`
   range to the chunks holding it and copies only those bytes out of the map. Contiguous
   little-endian doubles are a straight `memcpy`; float32 goes through vDSP; other types
   use typed loops. If the window runs past what has been indexed, the index is extended
   first.

The index stores one layout per distinct object list and ~32 bytes per segment rather
than per (segment × channel), so a log file with tens of thousands of appended segments
still indexes in a couple of megabytes whatever its channel count.

Supported: contiguous and interleaved raw data, big- and little-endian segments, multiple
segments and chunks, incremental and repeated object lists, "same as previous" raw data
indexes, all numeric types plus booleans, strings and timestamps, short final chunks left
by an interrupted writer, and best-effort DAQmx format-changing scalers with linear
scaling.

Not applied: NI scaling properties on regular (non-DAQmx) channels — raw stored values
are shown.

Timestamps are surfaced two ways: formatted `yyyy-MM-dd HH:mm:ss.SSS` in UTC for the
table, and seconds since the Unix epoch as numeric values so they can be plotted.

### Reader API

Everything above the parser talks to the `TDMSReader` protocol, so the implementation is
swappable:

```swift
func readMetadata(url:progress:) async throws -> TDMSFile
func readChannelData(file:channelID:startIndex:pointCount:progress:) async throws -> TDMSChannelData
func finishIndexing(progress:) async throws -> TDMSFile?
```

`readMetadata` returns as soon as the head slice is indexed. `finishIndexing` completes the
walk in the background and hands back a refreshed model with exact counts, reusing the same
identifiers so selections and already-loaded channel data survive the swap. Both report
real progress, which the UI shows as a determinate bar rather than a spinner.

`MockTDMSReader` (build with `TDMS_USE_MOCK_READER`) implements the same protocol against
synthetic data.

## Performance

Measured on an M4 Mac mini:

| File | Channel list + first samples | Exact sample counts |
|---|---|---|
| 29 MB, 3 groups, 198 channels, 1 segment | instant (~90 KB read) | immediate — the walk finishes on open |
| 25.4 GB, 4 channels, 1,578,718 segments, 789 M samples/channel | **0.02 s** | 13.9 s, in the background |

For reference, LabVIEW opens that same 25 GB file in about 13 s.

### Why opening is fast

The expensive part of a TDMS file is not the data, it is the segment chain. A log written
one segment per acquisition puts a lead-in every ~16 KB, so walking all of them means
reading the entire file — 13.9 s for 25 GB here, and that is disk-bound, not parser-bound.

Nothing on screen needs that walk. The channel list comes from the first segment's object
list, and the first 100,000 samples live in the first few hundred segments. So opening
indexes a 16 MB head slice and stops. Sample counts are extrapolated from that slice and
shown with a `~` (they land within ~0.1% on a uniform log); the walk then continues in the
background and the counts become exact. A read that asks for values past the indexed
region extends the index on the spot, so seeking to sample 700,000,000 works whether or
not the background pass has got there yet.

Reading channel data never scales with file size: the index resolves a value index to a
byte offset arithmetically, so a 100,000-sample window 700 million samples in comes back
as fast as one at the start.

### Why the background walk is fast

It only reads lead-ins and metadata, but those are spread across every page of the file,
so throughput is what matters. Three things got it from 62 s to 13.9 s on the 25 GB file:
`MADV_SEQUENTIAL` instead of `MADV_RANDOM` while walking (62 → 45 s), a sliding 64 MB
prefetch window ahead of the parser (45 → 26 s), and issuing that prefetch with Darwin's
`F_RDADVISE` — a real asynchronous read — rather than advising the mapping (26 → 13.9 s).
`MADV_RANDOM` is restored for channel reads, which do jump around.

Parsing is kept off the hot path too: identical metadata blocks are recognised by hash and
`memcmp` and replayed instead of re-parsed, which matters because appended logs re-declare
the same one or two object lists forever, often alternating between them.

If opening ever needs to be faster still, the remaining idea is to cache the index in a
sidecar keyed by size and mtime, or read NI's own `.tdms_index` file when one exists.

## Running

1. Open `TDMSee.xcodeproj`.
2. Build and run the `TDMSee` target.
3. Open a `.tdms` file using toolbar `Open` or `File > Open…`.

To run the UI against synthetic data instead of a real file, build with the
`TDMS_USE_MOCK_READER` compilation condition.

## Sandbox File Access

The app is sandboxed, so its reach outside the files you pick is set by build
settings rather than an entitlements file. Both configurations set:

- `ENABLE_USER_SELECTED_FILES = readwrite` — files chosen through the open panel,
  and the save location for CSV export
- `ENABLE_FILE_ACCESS_DOWNLOADS_FOLDER = readonly` — TDMS logs usually arrive in
  `~/Downloads`

Open Recent stores security-scoped bookmarks rather than paths, so remembered files
reopen after a relaunch without the user having to pick them again.

## License

MIT — see `LICENSE`.
