//! App-level description of an open file: what the sidebar, inspector and CLI show.

use std::borrow::Cow;
use std::path::PathBuf;

use crate::timestamp::{TimeZone, Timestamp};
use crate::types::{DataType, Properties, PropertyValue};

/// Stable channel identifier: its position in the file's index. Identifiers survive
/// the refresh that background indexing produces, so selections stay valid.
pub type ChannelId = usize;

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    /// The value as text; timestamps are in UTC.
    pub value: String,
    /// The time itself, when the property is a timestamp.
    pub timestamp: Option<Timestamp>,
}

impl Property {
    /// The value as text, with a timestamp shown in `zone`.
    pub fn text(&self, zone: TimeZone) -> Cow<'_, str> {
        match self.timestamp {
            Some(t) => Cow::Owned(t.format_in(zone)),
            None => Cow::Borrowed(&self.value),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileModel {
    pub path: PathBuf,
    pub display_name: String,
    pub size_bytes: u64,
    pub properties: Vec<Property>,
    pub groups: Vec<GroupModel>,
}

impl FileModel {
    pub fn channel_count(&self) -> usize {
        self.groups.iter().map(|g| g.channels.len()).sum()
    }

    pub fn channels(&self) -> impl Iterator<Item = &ChannelModel> {
        self.groups.iter().flat_map(|g| g.channels.iter())
    }

    pub fn channel(&self, id: ChannelId) -> Option<&ChannelModel> {
        self.channels().find(|c| c.id == id)
    }

    /// Finds a channel by `group/channel` or by bare channel name.
    pub fn find_channel(&self, group: Option<&str>, name: &str) -> Option<&ChannelModel> {
        self.channels()
            .find(|c| c.name == name && group.is_none_or(|g| g == c.group))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupModel {
    pub name: String,
    pub properties: Vec<Property>,
    pub channels: Vec<ChannelModel>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelModel {
    pub id: ChannelId,
    pub group: String,
    pub name: String,
    pub data_type: Option<DataType>,
    pub unit: Option<String>,
    pub description: Option<String>,
    pub properties: Vec<Property>,
    pub sample_rate: Option<f64>,
    /// `wf_start_time`, when the file has one that was filled in.
    pub start_time: Option<Timestamp>,
    /// `wf_start_offset`: seconds from the start time to the first sample.
    pub start_offset: f64,
    pub data_count: usize,
    /// True while `data_count` is extrapolated from the part of the file indexed so
    /// far; it becomes exact once indexing finishes.
    pub data_count_is_estimated: bool,
    /// Index into the series colour palette.
    pub color_index: usize,
}

impl ChannelModel {
    /// The channel's type as the app names it.
    pub fn type_name(&self) -> &'static str {
        self.data_type.map_or("unknown", DataType::display_name)
    }

    pub fn is_string(&self) -> bool {
        self.data_type == Some(DataType::String)
    }

    /// `1,000 pts`, or `~1,000 pts` while the count is an estimate.
    pub fn count_text(&self) -> String {
        format!(
            "{}{}",
            if self.data_count_is_estimated {
                "~"
            } else {
                ""
            },
            crate::format::grouped(self.data_count as u64)
        )
    }
}

/// A window of channel values. Numeric data lives in `values`; string channels also
/// carry the text in `strings` (with `values` zero), and timestamp channels carry the
/// exact times in `timestamps` alongside Unix seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelWindow {
    pub channel: ChannelId,
    pub start: usize,
    pub values: Vec<f64>,
    pub strings: Option<Vec<String>>,
    pub timestamps: Option<Vec<Timestamp>>,
    /// Seconds from the start of the channel, when a sample rate is known.
    pub times: Option<Vec<f64>>,
}

impl ChannelWindow {
    pub fn len(&self) -> usize {
        self.values
            .len()
            .max(self.strings.as_ref().map_or(0, Vec::len))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The text of a value in a string or timestamp channel, with timestamps shown in
    /// `zone`. `None` for numbers.
    pub fn text(&self, index: usize, zone: TimeZone) -> Option<Cow<'_, str>> {
        if let Some(times) = &self.timestamps {
            return times.get(index).map(|t| Cow::Owned(t.format_in(zone)));
        }
        let text = self.strings.as_ref()?.get(index)?;
        Some(Cow::Borrowed(text))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Statistics {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub std_dev: f64,
}

impl Statistics {
    /// Minimum, maximum, mean and population standard deviation.
    pub fn compute(values: &[f64]) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        let n = values.len() as f64;
        let min = values.iter().copied().fold(f64::INFINITY, f64::min);
        let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mean = values.iter().sum::<f64>() / n;
        let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
        Some(Self {
            min,
            max,
            mean,
            std_dev: variance.sqrt(),
        })
    }
}

pub(crate) fn map_properties(properties: &Properties) -> Vec<Property> {
    let mut out: Vec<Property> = properties
        .iter()
        .map(|(name, value)| Property {
            name: name.to_owned(),
            value: value.to_string(),
            timestamp: match value {
                PropertyValue::Timestamp(t) => Some(*t),
                _ => None,
            },
        })
        .collect();
    out.sort_by_cached_key(|p| p.name.to_lowercase());
    out
}

pub(crate) fn resolved_unit(properties: &Properties) -> Option<String> {
    ["unit_string", "Units", "units", "Unit", "unit"]
        .iter()
        .filter_map(|key| properties.get(key))
        .map(|v| v.to_string())
        .find(|v| !v.is_empty())
}

pub(crate) fn sample_rate(properties: &Properties) -> Option<f64> {
    if let Some(increment) = properties.get("wf_increment").and_then(|v| v.as_number()) {
        if increment != 0.0 {
            return Some(1.0 / increment);
        }
    }
    ["SampleRate", "sample_rate", "sampling_rate", "SamplingRate"]
        .iter()
        .find_map(|key| properties.get(key).and_then(|v| v.as_number()))
}

/// LabVIEW writes a start time nobody set as zero, the 1904 epoch; that is no time.
pub(crate) fn start_time(properties: &Properties) -> Option<Timestamp> {
    match properties.get("wf_start_time") {
        Some(PropertyValue::Timestamp(t)) if *t != Timestamp::default() => Some(*t),
        _ => None,
    }
}

pub(crate) fn start_offset(properties: &Properties) -> f64 {
    properties
        .get("wf_start_offset")
        .and_then(|v| v.as_number())
        .filter(|offset| offset.is_finite())
        .unwrap_or(0.0)
}

/// Series colours, in the order the Swift app assigned them.
pub const PALETTE_SIZE: usize = 10;
