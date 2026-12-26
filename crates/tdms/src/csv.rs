//! CSV export of a read window: an `Index` column, then one column per channel
//! headed `name [unit]`.

use std::borrow::Borrow;
use std::collections::HashMap;

use crate::format::swift_double;
use crate::model::{ChannelId, ChannelModel, ChannelWindow};
use crate::timestamp::TimeZone;

/// Serialises channels into a rectangular CSV table. Rows run to the longest
/// window; shorter channels leave their cells empty. The index counts rows of the
/// window from 0, as the Swift exporter did. Fields containing commas, quotes or
/// line breaks are quoted. Timestamps are written in `zone`.
pub fn export<W: Borrow<ChannelWindow>>(
    channels: &[&ChannelModel],
    windows: &HashMap<ChannelId, W>,
    zone: TimeZone,
) -> String {
    let mut header = vec!["Index".to_owned()];
    header.extend(channels.iter().map(|c| match &c.unit {
        Some(unit) => format!("{} [{}]", c.name, unit),
        None => c.name.clone(),
    }));

    let row_count = channels
        .iter()
        .filter_map(|c| windows.get(&c.id))
        .map(|w| w.borrow().len())
        .max()
        .unwrap_or(0);

    let mut lines = Vec::with_capacity(row_count + 1);
    lines.push(join(header.iter().map(String::as_str)));
    let mut row: Vec<String> = Vec::with_capacity(channels.len() + 1);
    for index in 0..row_count {
        row.clear();
        row.push(index.to_string());
        for channel in channels {
            row.push(cell(
                windows.get(&channel.id).map(Borrow::borrow),
                index,
                zone,
            ));
        }
        lines.push(join(row.iter().map(String::as_str)));
    }
    lines.join("\n")
}

/// The text of one cell: the string value when the channel has text, else the number.
pub fn cell(window: Option<&ChannelWindow>, index: usize, zone: TimeZone) -> String {
    let Some(window) = window else {
        return String::new();
    };
    if let Some(text) = window.text(index, zone) {
        return text.into_owned();
    }
    window
        .values
        .get(index)
        .map(|v| swift_double(*v))
        .unwrap_or_default()
}

fn join<'a>(fields: impl Iterator<Item = &'a str>) -> String {
    fields.map(escape).collect::<Vec<_>>().join(",")
}

fn escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}
