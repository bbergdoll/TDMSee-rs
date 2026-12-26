//! `tdmsee`: inspect and export National Instruments TDMS files from the terminal.
//!
//! The commands mirror the desktop app: the file summary from the toolbar, the
//! channel list from the sidebar, the metadata and statistics from the inspector,
//! the table view, and CSV export, all over the same read window (a start index and
//! a number of points).

use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};
use tdms::format::{byte_count, fixed, grouped};
use tdms::{ChannelModel, ChannelWindow, FileModel, Statistics, TdmsReader, TimeZone};

#[derive(Parser)]
#[command(
    name = "tdmsee",
    version,
    about = "Inspect and export National Instruments TDMS files"
)]
struct Cli {
    /// Show timestamps in this computer's time zone, with the UTC offset, instead of UTC.
    #[arg(long, global = true)]
    local_time: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the file summary: size, groups, channel count and file properties.
    Info {
        file: PathBuf,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Only index the head of the file, so counts of a large log are estimates.
        #[arg(long)]
        quick: bool,
    },
    /// List groups and channels with their type, sample count and unit.
    Channels {
        file: PathBuf,
        /// Only channels matching this filter (text, or a wildcard like `CAN*`).
        #[arg(short, long)]
        filter: Option<String>,
        #[arg(long)]
        json: bool,
        /// Only index the head of the file, so counts of a large log are estimates.
        #[arg(long)]
        quick: bool,
    },
    /// Show channel metadata and statistics over the read window.
    Metadata {
        #[command(flatten)]
        selection: Selection,
        #[command(flatten)]
        window: Window,
        #[arg(long)]
        json: bool,
    },
    /// Print channel values over the read window as a table.
    Read {
        #[command(flatten)]
        selection: Selection,
        #[command(flatten)]
        window: Window,
    },
    /// Print minimum, maximum, mean and standard deviation over the read window.
    Stats {
        #[command(flatten)]
        selection: Selection,
        #[command(flatten)]
        window: Window,
        #[arg(long)]
        json: bool,
    },
    /// Write channel values over the read window to CSV, one column per channel.
    Export {
        #[command(flatten)]
        selection: Selection,
        #[command(flatten)]
        window: Window,
        /// Output file, or `-` for standard output.
        #[arg(short, long, default_value = "tdms-export.csv")]
        output: PathBuf,
    },
}

#[derive(Args)]
struct Selection {
    file: PathBuf,
    /// Channels as `Group/Channel`, or a bare channel name when it is unique.
    channels: Vec<String>,
    /// Select channels matching a filter (text, or a wildcard like `CAN*`).
    #[arg(short, long)]
    filter: Option<String>,
    /// Select every channel in the file.
    #[arg(short, long)]
    all_channels: bool,
}

#[derive(Args, Clone, Copy)]
struct Window {
    /// First sample of the read window.
    #[arg(short, long, default_value_t = 0)]
    start: usize,
    /// Number of samples in the read window.
    #[arg(short, long, default_value_t = 100_000)]
    points: usize,
    /// Read every sample of each channel instead of a window.
    #[arg(long, conflicts_with_all = ["start", "points"])]
    all: bool,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // `tdmsee read big.tdms … | head` closes the pipe early; that is not a failure.
            if error.chain().any(|e| {
                e.downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            }) {
                return ExitCode::SUCCESS;
            }
            eprintln!("error: {error:#}");
            if let Some(suggestion) = error
                .downcast_ref::<tdms::Error>()
                .and_then(|e| e.recovery_suggestion())
            {
                eprintln!("{suggestion}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let zone = if cli.local_time {
        TimeZone::Local
    } else {
        TimeZone::Utc
    };
    match cli.command {
        Command::Info { file, json, quick } => {
            let reader = open(&file, !quick)?;
            let model = reader.file_model();
            if json {
                print_json(&file_json(&model, &reader, zone))
            } else {
                print_info(&model, &reader, zone)
            }
        }
        Command::Channels {
            file,
            filter,
            json,
            quick,
        } => {
            let reader = open(&file, !quick)?;
            let model = reader.file_model();
            let pattern = filter.unwrap_or_default();
            if json {
                let groups: Vec<Value> = model
                    .groups
                    .iter()
                    .map(|g| {
                        let channels: Vec<Value> = g
                            .channels
                            .iter()
                            .filter(|c| tdms::filter::matches(&pattern, &c.name))
                            .map(|c| channel_json(c, zone))
                            .collect();
                        json!({ "name": g.name, "channels": channels })
                    })
                    .collect();
                print_json(&json!(groups))
            } else {
                print_channels(&model, &pattern)
            }
        }
        Command::Metadata {
            selection,
            window,
            json,
        } => {
            let (mut reader, channels) = select(&selection)?;
            let windows = read_windows(&mut reader, &channels, window)?;
            if json {
                let out: Vec<Value> = channels
                    .iter()
                    .map(|c| {
                        let mut v = channel_json(c, zone);
                        v["statistics"] = stats_json(windows.get(&c.id), c);
                        v
                    })
                    .collect();
                print_json(&json!(out))
            } else {
                print_metadata(&channels, &windows, zone)
            }
        }
        Command::Read { selection, window } => {
            let (mut reader, channels) = select(&selection)?;
            let windows = read_windows(&mut reader, &channels, window)?;
            print_table(&channels, &windows, window_start(window), zone)
        }
        Command::Stats {
            selection,
            window,
            json,
        } => {
            let (mut reader, channels) = select(&selection)?;
            let windows = read_windows(&mut reader, &channels, window)?;
            if json {
                let out: Vec<Value> = channels
                    .iter()
                    .map(|c| {
                        json!({
                            "group": c.group,
                            "channel": c.name,
                            "statistics": stats_json(windows.get(&c.id), c),
                        })
                    })
                    .collect();
                print_json(&json!(out))
            } else {
                print_stats(&channels, &windows)
            }
        }
        Command::Export {
            selection,
            window,
            output,
        } => {
            let (mut reader, channels) = select(&selection)?;
            let windows = read_windows(&mut reader, &channels, window)?;
            let refs: Vec<&ChannelModel> = channels.iter().collect();
            let mut text = tdms::csv::export(&refs, &windows, zone);
            text.push('\n');
            if output == Path::new("-") {
                io::stdout().write_all(text.as_bytes())?;
            } else {
                std::fs::write(&output, text)
                    .with_context(|| format!("could not write {}", output.display()))?;
                let rows = windows.values().map(ChannelWindow::len).max().unwrap_or(0);
                eprintln!(
                    "Wrote {} rows × {} channels to {}",
                    grouped(rows as u64),
                    channels.len(),
                    output.display()
                );
            }
            Ok(())
        }
    }
}

// MARK: opening and selecting

/// Opens a file. With `complete`, the whole file is indexed so every count is exact;
/// otherwise only the head is, and reads extend the index as they need.
fn open(path: &Path, complete: bool) -> Result<TdmsReader> {
    let show_progress = io::stderr().is_terminal();
    let mut progress = |fraction: f64| {
        if show_progress {
            eprint!("\rIndexing… {:>3.0}%", fraction * 100.0);
        }
    };
    let mut reader = TdmsReader::open(path, &mut progress)
        .with_context(|| format!("could not open {}", path.display()))?;
    if complete {
        reader.advance_to_end(&mut progress)?;
    }
    if show_progress && reader.indexed_fraction() > 0.0 {
        eprint!("\r                \r");
    }
    if let Some(warning) = reader.warning() {
        eprintln!("warning: {warning}");
    }
    Ok(reader)
}

fn select(selection: &Selection) -> Result<(TdmsReader, Vec<ChannelModel>)> {
    let reader = open(&selection.file, false)?;
    let model = reader.file_model();
    let mut chosen: Vec<ChannelModel> = Vec::new();
    let mut push = |c: &ChannelModel| {
        if !chosen.iter().any(|x| x.id == c.id) {
            chosen.push(c.clone());
        }
    };

    if selection.all_channels {
        model.channels().for_each(&mut push);
    }
    if let Some(pattern) = &selection.filter {
        let matched: Vec<&ChannelModel> = model
            .channels()
            .filter(|c| tdms::filter::matches(pattern, &c.name))
            .collect();
        if matched.is_empty() {
            bail!("no channels match the filter {pattern:?}");
        }
        matched.into_iter().for_each(&mut push);
    }
    for spec in &selection.channels {
        push(resolve(&model, spec)?);
    }
    if chosen.is_empty() {
        bail!("no channels selected: name channels as Group/Channel, or use --filter or --all-channels");
    }
    Ok((reader, chosen))
}

/// Resolves `Group/Channel` (names may themselves contain `/`) or a unique bare name.
fn resolve<'a>(model: &'a FileModel, spec: &str) -> Result<&'a ChannelModel> {
    if let Some(c) = model
        .channels()
        .find(|c| format!("{}/{}", c.group, c.name) == spec)
    {
        return Ok(c);
    }
    let named: Vec<&ChannelModel> = model.channels().filter(|c| c.name == spec).collect();
    match named.as_slice() {
        [one] => Ok(one),
        [] => bail!("no channel named {spec:?} (run `tdmsee channels` to list them)"),
        many => {
            let options: Vec<String> = many
                .iter()
                .map(|c| format!("{}/{}", c.group, c.name))
                .collect();
            bail!(
                "{spec:?} is in more than one group; use one of: {}",
                options.join(", ")
            )
        }
    }
}

fn window_start(window: Window) -> usize {
    if window.all {
        0
    } else {
        window.start
    }
}

fn read_windows(
    reader: &mut TdmsReader,
    channels: &[ChannelModel],
    window: Window,
) -> Result<HashMap<usize, ChannelWindow>> {
    if window.all {
        reader.advance_to_end(&mut |_| {})?;
    }
    let mut out = HashMap::new();
    for channel in channels {
        let (start, count) = if window.all {
            (0, usize::MAX)
        } else {
            (window.start, window.points.max(1))
        };
        let data = reader.read_channel(channel.id, start, count, &mut |_| {})?;
        out.insert(channel.id, data);
    }
    Ok(out)
}

/// Statistics as the inspector shows them; string channels have none.
fn statistics(window: Option<&ChannelWindow>, channel: &ChannelModel) -> Option<Statistics> {
    if channel.is_string() {
        return None;
    }
    Statistics::compute(&window?.values)
}

// MARK: text output

fn print_info(model: &FileModel, reader: &TdmsReader, zone: TimeZone) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", model.display_name)?;
    writeln!(
        out,
        "{} • {} groups • {} channels",
        byte_count(model.size_bytes),
        model.groups.len(),
        model.channel_count()
    )?;
    if !reader.is_complete() {
        writeln!(
            out,
            "(only the head of the file is indexed; sample counts marked ~ are estimates)"
        )?;
    }
    if !model.properties.is_empty() {
        writeln!(out, "\nFile Properties")?;
        print_properties(&mut out, &model.properties, "  ", zone)?;
    }
    for group in &model.groups {
        writeln!(out, "\n{} ({} channels)", group.name, group.channels.len())?;
        print_properties(&mut out, &group.properties, "  ", zone)?;
    }
    Ok(())
}

fn print_properties(
    out: &mut impl Write,
    properties: &[tdms::Property],
    indent: &str,
    zone: TimeZone,
) -> Result<()> {
    let width = properties
        .iter()
        .map(|p| p.name.chars().count())
        .max()
        .unwrap_or(0);
    for p in properties {
        let value = p.text(zone).replace('\n', " ");
        writeln!(out, "{indent}{:<width$}  {value}", p.name)?;
    }
    Ok(())
}

fn print_channels(model: &FileModel, pattern: &str) -> Result<()> {
    let mut out = io::stdout().lock();
    let mut shown = 0;
    for group in &model.groups {
        let channels: Vec<&ChannelModel> = group
            .channels
            .iter()
            .filter(|c| tdms::filter::matches(pattern, &c.name))
            .collect();
        if channels.is_empty() && !pattern.trim().is_empty() {
            continue;
        }
        writeln!(out, "{} ({})", group.name, group.channels.len())?;
        let rows: Vec<[String; 4]> = channels
            .iter()
            .map(|c| {
                [
                    c.name.clone(),
                    c.type_name().to_owned(),
                    format!("{} pts", c.count_text()),
                    c.unit.clone().unwrap_or_default(),
                ]
            })
            .collect();
        write_rows(&mut out, &rows, "  ", &[false, false, true, false])?;
        shown += channels.len();
    }
    if !pattern.trim().is_empty() {
        writeln!(
            out,
            "{shown} of {} channels match {pattern:?}",
            model.channel_count()
        )?;
    }
    Ok(())
}

fn print_metadata(
    channels: &[ChannelModel],
    windows: &HashMap<usize, ChannelWindow>,
    zone: TimeZone,
) -> Result<()> {
    let mut out = io::stdout().lock();
    for (i, c) in channels.iter().enumerate() {
        if i > 0 {
            writeln!(out)?;
        }
        writeln!(out, "{} / {}", c.group, c.name)?;
        if let Some(description) = &c.description {
            writeln!(out, "  {description}")?;
        }
        let mut rows: Vec<tdms::Property> = Vec::new();
        let mut row = |name: &str, value: String| {
            rows.push(tdms::Property {
                name: name.into(),
                value,
                timestamp: None,
            })
        };
        if let Some(unit) = &c.unit {
            row("Unit", unit.clone());
        }
        row("Data Type", c.type_name().into());
        row(
            "Samples",
            if c.data_count_is_estimated {
                format!("~{} (still indexing)", c.data_count)
            } else {
                c.data_count.to_string()
            },
        );
        if let Some(rate) = c.sample_rate {
            row("Sample Rate", format!("{rate:.2} Hz"));
        }
        if let Some(s) = statistics(windows.get(&c.id), c) {
            row("Min", fixed(s.min, 4));
            row("Max", fixed(s.max, 4));
            row("Mean", fixed(s.mean, 4));
            row("Std Dev", fixed(s.std_dev, 4));
        }
        print_properties(&mut out, &rows, "  ", zone)?;
        if !c.properties.is_empty() {
            writeln!(out, "  Properties")?;
            print_properties(&mut out, &c.properties, "    ", zone)?;
        }
    }
    Ok(())
}

fn print_table(
    channels: &[ChannelModel],
    windows: &HashMap<usize, ChannelWindow>,
    start: usize,
    zone: TimeZone,
) -> Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    let row_count = windows.values().map(ChannelWindow::len).max().unwrap_or(0);
    let mut header = vec!["Index".to_owned()];
    header.extend(channels.iter().map(|c| match &c.unit {
        Some(unit) => format!("{} [{unit}]", c.name),
        None => c.name.clone(),
    }));
    writeln!(out, "{}", header.join("\t"))?;
    for i in 0..row_count {
        let mut row = vec![(start + i).to_string()];
        for c in channels {
            let w = windows.get(&c.id);
            // Text where the channel has it (strings, formatted timestamps), else %.6f.
            let text = match w {
                Some(w) => match w.text(i, zone) {
                    Some(text) => text.into_owned(),
                    None => w.values.get(i).map(|v| fixed(*v, 6)).unwrap_or_default(),
                },
                None => String::new(),
            };
            row.push(text.replace(['\t', '\n'], " "));
        }
        writeln!(out, "{}", row.join("\t"))?;
    }
    Ok(())
}

fn print_stats(channels: &[ChannelModel], windows: &HashMap<usize, ChannelWindow>) -> Result<()> {
    let mut out = io::stdout().lock();
    let mut rows = vec![[
        "Channel".to_owned(),
        "Samples".into(),
        "Min".into(),
        "Max".into(),
        "Mean".into(),
        "Std Dev".into(),
    ]];
    for c in channels {
        let w = windows.get(&c.id);
        let n = w.map_or(0, ChannelWindow::len);
        let s = statistics(w, c);
        let cell =
            |f: fn(&Statistics) -> f64| s.as_ref().map_or("—".to_owned(), |s| fixed(f(s), 4));
        rows.push([
            format!("{}/{}", c.group, c.name),
            grouped(n as u64),
            cell(|s| s.min),
            cell(|s| s.max),
            cell(|s| s.mean),
            cell(|s| s.std_dev),
        ]);
    }
    write_rows(&mut out, &rows, "", &[false, true, true, true, true, true])
}

/// Writes rows as aligned columns; `right[i]` right-aligns column `i`.
fn write_rows<const N: usize>(
    out: &mut impl Write,
    rows: &[[String; N]],
    indent: &str,
    right: &[bool; N],
) -> Result<()> {
    let mut widths = [0usize; N];
    for row in rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    for row in rows {
        let mut line = String::from(indent);
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                line.push_str("  ");
            }
            let pad = widths[i] - cell.chars().count();
            if right[i] {
                line.push_str(&" ".repeat(pad));
                line.push_str(cell);
            } else {
                line.push_str(cell);
                if i + 1 < N {
                    line.push_str(&" ".repeat(pad));
                }
            }
        }
        writeln!(out, "{}", line.trim_end())?;
    }
    Ok(())
}

// MARK: JSON output

fn print_json(value: &Value) -> Result<()> {
    writeln!(
        io::stdout().lock(),
        "{}",
        serde_json::to_string_pretty(value)?
    )?;
    Ok(())
}

fn properties_json(properties: &[tdms::Property], zone: TimeZone) -> Value {
    Value::Object(
        properties
            .iter()
            .map(|p| (p.name.clone(), Value::String(p.text(zone).into_owned())))
            .collect(),
    )
}

fn file_json(model: &FileModel, reader: &TdmsReader, zone: TimeZone) -> Value {
    json!({
        "name": model.display_name,
        "path": model.path,
        "size_bytes": model.size_bytes,
        "fully_indexed": reader.is_complete(),
        "properties": properties_json(&model.properties, zone),
        "groups": model.groups.iter().map(|g| json!({
            "name": g.name,
            "properties": properties_json(&g.properties, zone),
            "channels": g.channels.iter().map(|c| channel_json(c, zone)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn channel_json(c: &ChannelModel, zone: TimeZone) -> Value {
    json!({
        "group": c.group,
        "name": c.name,
        "data_type": c.type_name(),
        "samples": c.data_count,
        "samples_estimated": c.data_count_is_estimated,
        "unit": c.unit,
        "description": c.description,
        "sample_rate": c.sample_rate,
        "properties": properties_json(&c.properties, zone),
    })
}

fn stats_json(window: Option<&ChannelWindow>, channel: &ChannelModel) -> Value {
    let finite = |v: f64| {
        if v.is_finite() {
            json!(v)
        } else {
            json!(v.to_string())
        }
    };
    match statistics(window, channel) {
        Some(s) => json!({
            "samples": window.map_or(0, ChannelWindow::len),
            "min": finite(s.min),
            "max": finite(s.max),
            "mean": finite(s.mean),
            "std_dev": finite(s.std_dev),
        }),
        None => Value::Null,
    }
}
