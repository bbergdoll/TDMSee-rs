//! Preferences that survive relaunch: the Open Recent list, chart settings and
//! whether the inspector is shown. Stored as JSON in the platform config directory.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tdms::TimeZone;

pub const RECENT_LIMIT: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoomMode {
    XAxisOnly,
    #[default]
    XAndY,
}

impl ZoomMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::XAxisOnly => "X-Axis Only",
            Self::XAndY => "X and Y",
        }
    }
}

/// What pressing and dragging on the plot does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartTool {
    /// Drag a rectangle to zoom into it; click or scroll to zoom in steps.
    #[default]
    Zoom,
    /// Drag to move the view; scroll to move along the x-axis.
    Pan,
}

/// Which way a click zooms with the Zoom tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoomDirection {
    #[default]
    In,
    Out,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartStyle {
    #[default]
    Line,
    Points,
    LineAndPoints,
}

impl ChartStyle {
    pub const ALL: [ChartStyle; 3] = [Self::Line, Self::Points, Self::LineAndPoints];

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Points => "Points",
            Self::LineAndPoints => "Line + Points",
        }
    }

    pub fn draws_lines(self) -> bool {
        matches!(self, Self::Line | Self::LineAndPoints)
    }

    pub fn draws_points(self) -> bool {
        matches!(self, Self::Points | Self::LineAndPoints)
    }
}

/// What the table's first column shows for each row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowLabel {
    #[default]
    Index,
    /// Seconds from the start of the channel, as on the graph's axis.
    ElapsedTime,
    /// The date and time each sample was taken.
    DateTime,
}

impl RowLabel {
    pub const ALL: [RowLabel; 3] = [Self::Index, Self::ElapsedTime, Self::DateTime];

    pub fn label(self) -> &'static str {
        match self {
            Self::Index => "Index",
            Self::ElapsedTime => "Elapsed Time (s)",
            Self::DateTime => "Date and Time",
        }
    }
}

/// How [`TimeZone`] is stored; the reader crate does not depend on serde.
#[derive(Serialize, Deserialize)]
#[serde(remote = "TimeZone")]
enum StoredTimeZone {
    Utc,
    Local,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub recent_files: Vec<PathBuf>,
    pub cursor_enabled: bool,
    pub zoom_mode: ZoomMode,
    pub chart_tool: ChartTool,
    pub zoom_direction: ZoomDirection,
    pub chart_style: ChartStyle,
    pub inspector_shown: bool,
    pub row_label: RowLabel,
    /// The zone timestamps are shown and exported in.
    #[serde(with = "StoredTimeZone")]
    pub time_zone: TimeZone,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent_files: Vec::new(),
            cursor_enabled: false,
            zoom_mode: ZoomMode::XAndY,
            chart_tool: ChartTool::Zoom,
            zoom_direction: ZoomDirection::In,
            chart_style: ChartStyle::Line,
            inspector_shown: true,
            row_label: RowLabel::Index,
            time_zone: TimeZone::Utc,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        let mut settings: Self = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        settings.recent_files.truncate(RECENT_LIMIT);
        settings
    }

    pub fn save(&self) {
        let Some(path) = settings_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Puts a file at the top of the recent list, removing any earlier entry.
    pub fn remember(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent_files.retain(|p| *p != path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(RECENT_LIMIT);
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
    }
}

/// `<config dir>/TDMSee/settings.json`: Application Support on macOS, `%APPDATA%`
/// on Windows, `$XDG_CONFIG_HOME` (or `~/.config`) elsewhere.
fn settings_path() -> Option<PathBuf> {
    let env = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }?;
    Some(base.join("TDMSee").join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_most_recent_first_and_capped() {
        let mut s = Settings::default();
        for i in 0..7 {
            s.remember(Path::new(&format!("/nonexistent/{i}.tdms")));
        }
        s.remember(Path::new("/nonexistent/4.tdms"));
        let names: Vec<_> = s
            .recent_files
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["4.tdms", "6.tdms", "5.tdms", "3.tdms", "2.tdms"]);
    }

    #[test]
    fn unknown_or_missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"cursor_enabled": true, "extra": 1}"#).unwrap();
        assert!(s.cursor_enabled && s.inspector_shown);
        assert_eq!(s.chart_style, ChartStyle::Line);
        assert_eq!(s.time_zone, TimeZone::Utc);
    }

    #[test]
    fn time_zone_survives_relaunch() {
        let s = Settings {
            time_zone: TimeZone::Local,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    }
}
