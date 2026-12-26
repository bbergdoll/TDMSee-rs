//! File, channel and read-window state for the app: a port of the Swift
//! `TDMSViewModel` without any UI toolkit, so its rules can be tested directly.
//! The GPUI layer drives reads and calls back in with their results.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tdms::format::{grouped, percent};
use tdms::{ChannelId, ChannelModel, ChannelWindow, FileModel, Statistics, TimeZone, Timestamp};

use crate::settings::RowLabel;

pub const DEFAULT_POINT_COUNT: usize = 100_000;
pub const SIZE_PRESETS: [usize; 4] = [1_000, 10_000, 100_000, 1_000_000];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Table,
    Graph,
}

/// What the first column of a group shows for each sample, counted from the start of
/// the channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowTimes {
    Index,
    /// Seconds from the same zero as the graph's axis, which is `offset` before the
    /// channel starts.
    Elapsed {
        interval: f64,
        offset: f64,
    },
    DateTime {
        interval: f64,
        start: Timestamp,
    },
}

impl RowTimes {
    pub fn kind(&self) -> RowLabel {
        match self {
            Self::Index => RowLabel::Index,
            Self::Elapsed { .. } => RowLabel::ElapsedTime,
            Self::DateTime { .. } => RowLabel::DateTime,
        }
    }

    pub fn text(&self, sample: usize, zone: TimeZone) -> String {
        match *self {
            Self::Index => sample.to_string(),
            Self::Elapsed { interval, offset } => {
                format!("{:.6}", offset + sample as f64 * interval)
            }
            Self::DateTime { interval, start } => start
                .plus_seconds(sample as f64 * interval)
                .format_micros_in(zone),
        }
    }
}

/// Channels shown side by side in the table behind one column of row labels.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnGroup {
    pub times: RowTimes,
    /// The channels' sample rate, when the labels are times.
    pub rate: Option<f64>,
    /// Why the group does not line up with the others, when it cannot.
    pub note: Option<&'static str>,
    /// Positions in the list of channels that was grouped.
    pub channels: Vec<usize>,
}

/// The kind of label to use when `wanted` is chosen: dates need a start time and
/// elapsed times a sample rate, in at least one of the channels.
pub fn available_label(wanted: RowLabel, channels: &[&ChannelModel]) -> RowLabel {
    let mut sampled = channels.iter().filter(|c| is_sampled(c)).peekable();
    if wanted == RowLabel::Index || sampled.peek().is_none() {
        RowLabel::Index
    } else if wanted == RowLabel::DateTime && !sampled.any(|c| c.start_time.is_some()) {
        RowLabel::ElapsedTime
    } else {
        wanted
    }
}

/// Splits the table's channels into groups whose samples were taken at the same times:
/// a row is one sample number, so channels only share its time if they share a rate and
/// a start. Groups come in the order of their first channels. Channels without a rate
/// go by index, and a channel without a start time shows elapsed time even when dates
/// are chosen. Labelled by index, everything is one group.
pub fn column_groups(wanted: RowLabel, channels: &[&ChannelModel]) -> Vec<ColumnGroup> {
    let label = available_label(wanted, channels);
    if label == RowLabel::Index {
        return vec![ColumnGroup {
            times: RowTimes::Index,
            rate: None,
            note: None,
            channels: (0..channels.len()).collect(),
        }];
    }
    let mut groups: Vec<(Placement, ColumnGroup)> = Vec::new();
    for (i, (c, placement)) in channels.iter().zip(placements(channels)).enumerate() {
        let rate = c.sample_rate.filter(|_| is_sampled(c));
        let same_rate = |other: Option<f64>| match (rate, other) {
            // Rates worked out from an increment can differ in the last digit.
            (Some(a), Some(b)) => (a - b).abs() <= a * 1e-9,
            (a, b) => a == b,
        };
        if let Some((_, group)) = groups
            .iter_mut()
            .find(|(p, group)| *p == placement && same_rate(group.rate))
        {
            group.channels.push(i);
            continue;
        }
        let times = match (rate.map(|r| 1.0 / r), c.start_time) {
            (None, _) => RowTimes::Index,
            (Some(interval), Some(start)) if label == RowLabel::DateTime => RowTimes::DateTime {
                interval,
                start: start.plus_seconds(c.start_offset),
            },
            (Some(interval), _) => RowTimes::Elapsed {
                interval,
                offset: placement.offset,
            },
        };
        let group = ColumnGroup {
            times,
            rate,
            note: placement.note,
            channels: vec![i],
        };
        groups.push((placement, group));
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Whether a channel's samples have times.
fn is_sampled(channel: &ChannelModel) -> bool {
    channel.sample_rate.is_some_and(|r| r > 0.0)
}

/// Where a channel goes on the graph's x-axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    /// Seconds from the axis's zero to the start of the channel.
    pub offset: f64,
    /// Why the channel does not line up with the others, when it cannot.
    pub note: Option<&'static str>,
}

/// Places channels by when they were recorded: `wf_start_time` plus `wf_start_offset`,
/// with zero at the earliest of them. A channel that lacks what it takes is drawn from
/// zero (or its own offset) with a note saying so, if others do have it.
pub fn placements(channels: &[&ChannelModel]) -> Vec<Placement> {
    let any_sampled = channels.iter().any(|c| is_sampled(c));
    // Measured from one of the start times, to keep the precision of the differences.
    let reference = channels
        .iter()
        .filter(|c| is_sampled(c))
        .find_map(|c| c.start_time);
    let start = |c: &ChannelModel| {
        c.start_time
            .zip(reference)
            .map(|(t, reference)| t.seconds_since(&reference) + c.start_offset)
    };
    let earliest = channels
        .iter()
        .filter(|c| is_sampled(c))
        .filter_map(|c| start(c))
        .fold(f64::INFINITY, f64::min);
    channels
        .iter()
        .map(|c| {
            if !is_sampled(c) {
                // Drawn by sample number, which means nothing on an axis in seconds.
                return Placement {
                    offset: 0.0,
                    note: any_sampled.then_some("no sample rate"),
                };
            }
            match start(c) {
                Some(start) => Placement {
                    offset: start - earliest,
                    note: None,
                },
                None => Placement {
                    offset: c.start_offset,
                    note: reference.map(|_| "no start time"),
                },
            }
        })
        .collect()
}

/// Each analysis tab keeps its own channel selection and table/graph choice.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisTab {
    pub id: u64,
    pub title: String,
    pub selected: HashSet<ChannelId>,
    pub view_mode: ViewMode,
}

pub struct AppState {
    pub file: Option<FileModel>,
    pub tabs: Vec<AnalysisTab>,
    pub active_tab: u64,
    next_tab_id: u64,
    pub search_text: String,
    pub read_start: usize,
    pub read_count: usize,
    /// Loaded windows for the current read window, by channel.
    pub channel_data: HashMap<ChannelId, Arc<ChannelWindow>>,
    /// The window `channel_data` was read for.
    loaded_window: (usize, usize),
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            file: None,
            tabs: vec![Self::make_tab(1, 1)],
            active_tab: 1,
            next_tab_id: 2,
            search_text: String::new(),
            read_start: 0,
            read_count: DEFAULT_POINT_COUNT,
            channel_data: HashMap::new(),
            loaded_window: (0, DEFAULT_POINT_COUNT),
        }
    }

    fn make_tab(id: u64, number: usize) -> AnalysisTab {
        AnalysisTab {
            id,
            title: format!("Tab {number}"),
            selected: HashSet::new(),
            view_mode: ViewMode::Table,
        }
    }

    // MARK: file

    /// Clears per-file state before opening another file.
    pub fn begin_open(&mut self) {
        self.channel_data.clear();
        // A filter left over from the previous file would silently hide channels.
        self.search_text.clear();
        self.read_start = 0;
        self.read_count = self.read_count.max(1);
        self.loaded_window = (self.read_start, self.read_count);
        self.tabs = vec![Self::make_tab(self.next_tab_id, 1)];
        self.active_tab = self.next_tab_id;
        self.next_tab_id += 1;
    }

    pub fn set_file(&mut self, file: FileModel) {
        self.file = Some(file);
    }

    /// Swaps in a refreshed model (exact counts after background indexing).
    /// Channel identifiers are stable, so selections and loaded data survive.
    pub fn refresh_file(&mut self, file: FileModel) {
        if self.file.as_ref().is_some_and(|f| f.path == file.path) {
            self.file = Some(file);
        }
    }

    // MARK: tabs

    pub fn tab(&self) -> &AnalysisTab {
        self.tabs
            .iter()
            .find(|t| t.id == self.active_tab)
            .unwrap_or(&self.tabs[0])
    }

    fn tab_mut(&mut self) -> &mut AnalysisTab {
        let id = self.active_tab;
        let index = self.tabs.iter().position(|t| t.id == id).unwrap_or(0);
        &mut self.tabs[index]
    }

    pub fn view_mode(&self) -> ViewMode {
        self.tab().view_mode
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.tab_mut().view_mode = mode;
    }

    pub fn selected(&self) -> &HashSet<ChannelId> {
        &self.tab().selected
    }

    pub fn add_tab(&mut self) {
        let number = self.tabs.len() + 1;
        let tab = Self::make_tab(self.next_tab_id, number);
        self.next_tab_id += 1;
        self.active_tab = tab.id;
        self.tabs.push(tab);
    }

    /// Closes a tab, keeping at least one.
    pub fn close_tab(&mut self, id: u64) {
        if self.tabs.len() <= 1 {
            return;
        }
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(index);
        if self.active_tab == id {
            self.active_tab = self.tabs[index.min(self.tabs.len() - 1)].id;
        }
    }

    pub fn activate_tab(&mut self, id: u64) {
        if self.tabs.iter().any(|t| t.id == id) {
            self.active_tab = id;
        }
    }

    /// Renames a tab if the title is non-empty after trimming.
    pub fn rename_tab(&mut self, id: u64, title: &str) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.title = title.to_owned();
        }
    }

    // MARK: channels

    /// Selected channels, in file order.
    pub fn selected_channels(&self) -> Vec<&ChannelModel> {
        let selected = self.selected();
        match &self.file {
            Some(file) => file
                .channels()
                .filter(|c| selected.contains(&c.id))
                .collect(),
            None => Vec::new(),
        }
    }

    pub fn matches_filter(&self, channel: &ChannelModel) -> bool {
        tdms::filter::matches(&self.search_text, &channel.name)
    }

    pub fn filtered_selected_channels(&self) -> Vec<&ChannelModel> {
        self.selected_channels()
            .into_iter()
            .filter(|c| self.matches_filter(c))
            .collect()
    }

    pub fn selection_count_text(&self) -> String {
        format!("{} selected", self.selected().len())
    }

    pub fn toggle_channel(&mut self, id: ChannelId) {
        let selected = &mut self.tab_mut().selected;
        if !selected.remove(&id) {
            selected.insert(id);
        }
    }

    pub fn select_all(&mut self) {
        let all: HashSet<ChannelId> = self
            .file
            .as_ref()
            .map(|f| f.channels().map(|c| c.id).collect())
            .unwrap_or_default();
        self.tab_mut().selected = all;
    }

    pub fn deselect_all(&mut self) {
        self.tab_mut().selected.clear();
        self.channel_data.clear();
    }

    // MARK: read window

    /// The largest total sample count across the selected channels.
    pub fn max_selected_samples(&self) -> usize {
        self.selected_channels()
            .iter()
            .map(|c| c.data_count)
            .max()
            .unwrap_or(0)
    }

    pub fn total_is_estimated(&self) -> bool {
        self.selected_channels()
            .iter()
            .any(|c| c.data_count_is_estimated)
    }

    pub fn can_navigate_back(&self) -> bool {
        self.read_start > 0
    }

    pub fn can_navigate_forward(&self) -> bool {
        let total = self.max_selected_samples();
        total > 0 && self.read_start + self.read_count < total
    }

    /// Shifts the window back by one window (clamped to 0).
    pub fn navigate_back(&mut self) {
        self.read_start = self.read_start.saturating_sub(self.read_count.max(1));
        self.apply_read_window();
    }

    pub fn navigate_forward(&mut self) {
        self.read_start += self.read_count.max(1);
        self.apply_read_window();
    }

    /// Returns true when the window moved.
    pub fn jump_to_start(&mut self) -> bool {
        if self.read_start == 0 {
            return false;
        }
        self.read_start = 0;
        self.apply_read_window();
        true
    }

    /// Moves to the last full window of the channel.
    pub fn jump_to_end(&mut self) -> bool {
        let total = self.max_selected_samples();
        if total == 0 {
            return false;
        }
        let start = total.saturating_sub(self.read_count.max(1));
        if start == self.read_start {
            return false;
        }
        self.read_start = start;
        self.apply_read_window();
        true
    }

    /// Resizes the window, keeping it inside the channel: shrinking near the end
    /// leaves it where it is rather than jumping back to the start.
    pub fn set_point_count(&mut self, count: usize) -> bool {
        let count = count.max(1);
        if count == self.read_count {
            return false;
        }
        self.read_count = count;
        let total = self.max_selected_samples();
        if total > 0 {
            self.read_start = self.read_start.min(total.saturating_sub(count));
        }
        self.apply_read_window();
        true
    }

    /// Sets an exact window (typed start and points). Returns false when unchanged.
    pub fn commit_window(&mut self, start: usize, count: usize) -> bool {
        let count = count.max(1);
        if start == self.read_start && count == self.read_count {
            return false;
        }
        self.read_start = start;
        self.read_count = count;
        self.apply_read_window();
        true
    }

    /// Drops loaded data so the selected channels re-read with the current window.
    pub fn apply_read_window(&mut self) {
        self.read_count = self.read_count.max(1);
        self.channel_data.clear();
    }

    /// Selected channels that still need reading for the current window.
    pub fn channels_to_load(&mut self) -> Vec<ChannelId> {
        let window = (self.read_start, self.read_count.max(1));
        if self.loaded_window != window {
            self.channel_data.clear();
            self.loaded_window = window;
        }
        self.selected_channels()
            .iter()
            .map(|c| c.id)
            .filter(|id| !self.channel_data.contains_key(id))
            .collect()
    }

    /// Stores a read result if it still belongs to the current window.
    pub fn store(&mut self, start: usize, count: usize, data: ChannelWindow) {
        if (start, count) == self.loaded_window {
            self.channel_data.insert(data.channel, Arc::new(data));
        }
    }

    pub fn window(&self) -> (usize, usize) {
        (self.read_start, self.read_count.max(1))
    }

    /// "1–100,000 of 789,359,000 · 12.7% in, 0.01% of channel"
    pub fn window_summary(&self, draft_start: usize) -> Option<String> {
        let total = self.max_selected_samples();
        if total == 0 {
            return None;
        }
        let count = self.read_count.max(1);
        let first = draft_start.min(total.saturating_sub(count));
        let last = total.min(first + count);
        let share = count.min(total) as f64 / total as f64 * 100.0;
        let position = if total > count {
            first as f64 / (total - count) as f64 * 100.0
        } else {
            0.0
        };
        Some(format!(
            "{}–{} of {}{} · {} in, {} of channel",
            grouped(first as u64 + 1),
            grouped(last as u64),
            if self.total_is_estimated() { "~" } else { "" },
            grouped(total as u64),
            percent(position),
            percent(share)
        ))
    }

    /// Statistics over the loaded window; string channels have none.
    pub fn statistics(&self, channel: &ChannelModel) -> Option<Statistics> {
        if channel.is_string() {
            return None;
        }
        Statistics::compute(&self.channel_data.get(&channel.id)?.values)
    }

    /// Legend label: the channel name, qualified with its group when another
    /// plotted channel shares the name.
    pub fn chart_label(&self, channel: &ChannelModel, plotted: &[&ChannelModel]) -> String {
        if plotted.iter().filter(|c| c.name == channel.name).count() > 1 {
            format!("{} · {}", channel.group, channel.name)
        } else {
            channel.name.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdms::GroupModel;

    fn file(counts: &[(&str, &str, usize)]) -> FileModel {
        let mut groups: Vec<GroupModel> = Vec::new();
        for (id, (group, name, count)) in counts.iter().enumerate() {
            if !groups.iter().any(|g| g.name == *group) {
                groups.push(GroupModel {
                    name: group.to_string(),
                    properties: vec![],
                    channels: vec![],
                });
            }
            let g = groups.iter_mut().find(|g| g.name == *group).unwrap();
            g.channels.push(ChannelModel {
                id,
                group: group.to_string(),
                name: name.to_string(),
                data_type: Some(tdms::DataType::F64),
                unit: None,
                description: None,
                properties: vec![],
                sample_rate: None,
                start_time: None,
                start_offset: 0.0,
                data_count: *count,
                data_count_is_estimated: false,
                color_index: id,
            });
        }
        FileModel {
            path: "x.tdms".into(),
            display_name: "x.tdms".into(),
            size_bytes: 0,
            properties: vec![],
            groups,
        }
    }

    fn state() -> AppState {
        let mut s = AppState::new();
        s.begin_open();
        s.set_file(file(&[
            ("DUT1", "VBatt", 500_000),
            ("DUT2", "VBatt", 250_000),
            ("DUT2", "CAN_H", 10),
        ]));
        s
    }

    #[test]
    fn navigation_clamps_to_channel() {
        let mut s = state();
        s.toggle_channel(0);
        assert!(!s.can_navigate_back());
        assert!(s.can_navigate_forward());
        s.navigate_forward();
        assert_eq!(s.read_start, 100_000);
        assert!(s.jump_to_end());
        assert_eq!(s.read_start, 400_000);
        assert!(!s.can_navigate_forward());
        // Shrinking near the end keeps the window in place.
        assert!(s.set_point_count(1_000));
        assert_eq!(s.read_start, 400_000);
        // Growing past the end pulls the start back inside the channel.
        assert!(s.set_point_count(200_000));
        assert_eq!(s.read_start, 300_000);
        s.navigate_back();
        s.navigate_back();
        assert_eq!(s.read_start, 0);
        assert!(!s.jump_to_start());
        assert!(!s.commit_window(0, 200_000));
    }

    #[test]
    fn tabs_keep_their_own_selection_and_mode() {
        let mut s = state();
        s.toggle_channel(1);
        s.set_view_mode(ViewMode::Graph);
        let first = s.active_tab;
        s.add_tab();
        assert_eq!(s.tab().title, "Tab 2");
        assert!(s.selected().is_empty());
        assert_eq!(s.view_mode(), ViewMode::Table);
        s.activate_tab(first);
        assert!(s.selected().contains(&1));
        assert_eq!(s.view_mode(), ViewMode::Graph);
        s.rename_tab(first, "  Overview ");
        assert_eq!(s.tab().title, "Overview");
        s.rename_tab(first, "   ");
        assert_eq!(s.tab().title, "Overview");
        s.close_tab(first);
        assert_eq!(s.tabs.len(), 1);
        s.close_tab(s.active_tab);
        assert_eq!(s.tabs.len(), 1, "the last tab stays");
    }

    #[test]
    fn filter_and_labels() {
        let mut s = state();
        s.select_all();
        s.search_text = "vbatt".into();
        assert_eq!(s.filtered_selected_channels().len(), 2);
        s.search_text = "CAN*".into();
        let names: Vec<_> = s
            .filtered_selected_channels()
            .iter()
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(names, ["CAN_H"]);
        s.search_text.clear();
        let plotted = s.selected_channels();
        assert_eq!(s.chart_label(plotted[0], &plotted), "DUT1 · VBatt");
        assert_eq!(s.chart_label(plotted[2], &plotted), "CAN_H");
        assert_eq!(s.selection_count_text(), "3 selected");
    }

    #[test]
    fn loads_only_missing_channels_for_current_window() {
        let mut s = state();
        s.toggle_channel(0);
        s.toggle_channel(2);
        assert_eq!(s.channels_to_load(), vec![0, 2]);
        let (start, count) = s.window();
        s.store(
            start,
            count,
            ChannelWindow {
                channel: 0,
                ..Default::default()
            },
        );
        assert_eq!(s.channels_to_load(), vec![2]);
        // A result for a stale window is dropped.
        s.store(
            5,
            5,
            ChannelWindow {
                channel: 2,
                ..Default::default()
            },
        );
        assert_eq!(s.channels_to_load(), vec![2]);
        s.navigate_forward();
        assert_eq!(s.channels_to_load(), vec![0, 2]);
    }

    #[test]
    fn columns_are_grouped_by_rate_and_start() {
        let mut s = state();
        s.select_all();
        let mut c: Vec<ChannelModel> = s.selected_channels().into_iter().cloned().collect();
        let group = |kind, c: &[ChannelModel]| column_groups(kind, &c.iter().collect::<Vec<_>>());
        let members = |groups: &[ColumnGroup]| -> Vec<Vec<usize>> {
            groups.iter().map(|g| g.channels.clone()).collect()
        };
        let first = |g: &ColumnGroup| g.times.text(0, TimeZone::Utc);
        let (elapsed, date) = (RowLabel::ElapsedTime, RowLabel::DateTime);

        // No rates: every kind falls back to one group by index.
        for kind in RowLabel::ALL {
            let groups = group(kind, &c);
            assert_eq!(members(&groups), [[0, 1, 2]]);
            assert_eq!(groups[0].times, RowTimes::Index);
        }

        // The first and last match, give or take rounding, and move together.
        c[0].sample_rate = Some(1000.0);
        c[1].sample_rate = Some(500.0);
        c[2].sample_rate = Some(1000.0 * (1.0 + 1e-15));
        let groups = group(elapsed, &c);
        assert_eq!(members(&groups), [vec![0, 2], vec![1]]);
        assert_eq!(groups[0].times.text(100_003, TimeZone::Utc), "100.003000");
        assert_eq!(groups[1].times.text(3, TimeZone::Utc), "0.006000");
        // Dates need a start time.
        assert_eq!(group(date, &c), groups);
        assert_eq!(members(&group(RowLabel::Index, &c)), [[0, 1, 2]]);

        // The same rate from different starts is two groups, on the graph's zero.
        let start = Timestamp::new(3_872_932_200, 0);
        c.iter_mut().for_each(|c| c.start_time = Some(start));
        c[2].start_offset = 0.25;
        let groups = group(elapsed, &c);
        assert_eq!(members(&groups), [[0], [1], [2]]);
        assert_eq!(first(&groups[2]), "0.250000");
        let groups = group(date, &c);
        assert_eq!(first(&groups[0]), "2026-09-22 14:30:00.000000");
        assert_eq!(first(&groups[2]), "2026-09-22 14:30:00.250000");

        // Channels missing a start or a rate say so and show what they can.
        c[1].start_time = None;
        c[2].sample_rate = None;
        let groups = group(date, &c);
        assert_eq!(groups[1].times.kind(), elapsed);
        assert_eq!(groups[1].note, Some("no start time"));
        assert_eq!(groups[2].times, RowTimes::Index);
        assert_eq!(groups[2].note, Some("no sample rate"));
    }

    #[test]
    fn channels_are_placed_by_start_time() {
        let mut s = state();
        s.select_all();
        let mut c: Vec<ChannelModel> = s.selected_channels().into_iter().cloned().collect();
        let place = |c: &[ChannelModel]| -> Vec<(f64, Option<&str>)> {
            placements(&c.iter().collect::<Vec<_>>())
                .iter()
                .map(|p| (p.offset, p.note))
                .collect()
        };
        assert_eq!(place(&c), [(0.0, None); 3], "all by sample number");

        // Without start times, the offsets alone count.
        c.iter_mut().for_each(|c| c.sample_rate = Some(10.0));
        c[1].start_offset = 0.25;
        assert_eq!(place(&c), [(0.0, None), (0.25, None), (0.0, None)]);

        // Zero is the earliest start, whichever channel has it.
        let time = |seconds: i64| Some(tdms::Timestamp::new(3_872_932_200 + seconds, 0));
        c[0].start_time = time(60);
        c[1].start_time = time(0);
        c[2].start_time = time(1);
        assert_eq!(place(&c), [(59.75, None), (0.0, None), (0.75, None)]);

        c[2].start_time = None;
        assert_eq!(place(&c)[2], (0.0, Some("no start time")));
        c[2].sample_rate = None;
        assert_eq!(place(&c)[2], (0.0, Some("no sample rate")));
    }

    #[test]
    fn window_summary_text() {
        let mut s = state();
        s.toggle_channel(0);
        assert_eq!(
            s.window_summary(0).unwrap(),
            "1–100,000 of 500,000 · 0.00% in, 20% of channel"
        );
        assert_eq!(
            s.window_summary(400_000).unwrap(),
            "400,001–500,000 of 500,000 · 100% in, 20% of channel"
        );
        s.deselect_all();
        assert!(s.window_summary(0).is_none());
    }
}
