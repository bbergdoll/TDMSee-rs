//! The main window: state, actions, and the background work behind them.
//!
//! All file access runs on the background executor behind one mutex, so channel
//! reads and background indexing take turns as they did on the Swift app's serial
//! queue, and the UI thread never waits on the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    actions, App, AppContext, Context, Entity, FocusHandle, Focusable, Menu, MenuItem,
    PathPromptOptions, Pixels, Point, Subscription, Task, UniformListScrollHandle, Window,
};
use tdms::{ChannelId, ChannelModel, FileModel, TdmsReader, TimeZone, BACKGROUND_SLICE};

use crate::chart::{self, ChartState, Series};
use crate::settings::{ChartStyle, ChartTool, RowLabel, Settings, ZoomDirection, ZoomMode};
use crate::state::{placements, AppState, ViewMode};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;

pub const REPOSITORY_URL: &str = "https://github.com/bbergdoll/TDMSee-rs";

actions!(
    tdmsee,
    [
        Open,
        ExportCsv,
        ApplyWindow,
        PreviousWindow,
        NextWindow,
        JumpToStart,
        JumpToEnd,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        UndoZoom,
        RedoZoom,
        ToggleCursor,
        ToggleInspector,
        ShowTable,
        ShowGraph,
        ChartStyleLine,
        ChartStylePoints,
        ChartStyleLineAndPoints,
        ZoomModeXOnly,
        ZoomModeXAndY,
        ZoomTool,
        PanTool,
        TimeZoneUtc,
        TimeZoneLocal,
        RowLabelIndex,
        RowLabelElapsedTime,
        RowLabelDateTime,
        ClearRecent,
        AddTab,
        About,
        Help,
        Quit,
    ]
);

/// Opens one of the Open Recent entries.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = tdmsee, no_json)]
pub struct OpenRecent {
    pub index: usize,
}

/// The open reader, tagged with the file generation it belongs to.
pub struct OpenFile {
    pub generation: u64,
    pub reader: TdmsReader,
}

pub type SharedReader = Arc<Mutex<Option<OpenFile>>>;

#[derive(Default)]
pub struct Loading {
    pub active: bool,
    /// True only while a file is being opened, as opposed to a channel read.
    pub opening: bool,
    /// Whether to show progress. Reads that finish quickly never show it, so the
    /// toolbar does not flash.
    pub indicator: bool,
    pub status: String,
    pub progress: Arc<AtomicU64>,
}

impl Loading {
    pub fn progress(&self) -> f64 {
        f64::from_bits(self.progress.load(Ordering::Relaxed))
    }

    fn set_progress(&self, value: f64) {
        self.progress.store(value.to_bits(), Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    SizePresets,
    ChartStyle,
    ZoomMode,
    TimeZone,
    RowLabel,
    Recent,
    TabMenu(u64),
}

pub struct Modal {
    pub title: String,
    pub message: String,
    pub detail: Option<String>,
    pub link: Option<&'static str>,
}

/// How long a read must run before it is worth showing progress.
const LOAD_INDICATOR_DELAY: Duration = Duration::from_millis(250);

pub struct AppView {
    pub state: AppState,
    pub settings: Settings,
    pub reader: SharedReader,
    pub generation: u64,
    pub loading: Loading,
    pub modal: Option<Modal>,
    pub popup: Option<(Popup, Point<Pixels>)>,
    pub collapsed_groups: HashSet<String>,
    pub show_file_properties: bool,
    pub show_channel_metadata: bool,
    pub chart: ChartState,
    pub filter_input: Entity<TextInput>,
    pub start_input: Entity<TextInput>,
    pub points_input: Entity<TextInput>,
    pub rename_input: Entity<TextInput>,
    pub renaming_tab: Option<u64>,
    /// Scrubber position while dragging; committed on release.
    pub draft_start: usize,
    pub scrub_anchor: Option<(f32, usize)>,
    pub scrubber_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
    pub table_scroll: UniformListScrollHandle,
    /// The table's sideways scroll, shared by its header and rows.
    pub table_hscroll: gpui::ScrollHandle,
    pub table_vbar_drag: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    pub table_hbar_drag: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    /// A press on the drawn title bar that has not moved yet (see window_frame).
    pub title_bar_drag: std::rc::Rc<std::cell::Cell<bool>>,
    pub sidebar_scroll: UniformListScrollHandle,
    /// Where the channel list's scrollbar thumb was grabbed, while dragging it.
    pub sidebar_scrollbar_drag: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    pub focus_handle: FocusHandle,
    pub window_title: String,
    load_task: Option<Task<()>>,
    index_task: Option<Task<()>>,
    ticker: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_input = cx.new(|cx| TextInput::new("Channel Filter (e.g. CAN*)", window, cx));
        let start_input = cx.new(|cx| {
            let mut input = TextInput::new("0", window, cx);
            input.right_aligned = true;
            input
        });
        let points_input = cx.new(|cx| {
            let mut input = TextInput::new("100000", window, cx);
            input.right_aligned = true;
            input
        });
        let rename_input = cx.new(|cx| TextInput::new("Tab Name", window, cx));

        let subscriptions = vec![
            cx.subscribe_in(&filter_input, window, |this, input, event, _, cx| {
                if *event == InputEvent::Changed {
                    this.state.search_text = input.read(cx).text().to_owned();
                    cx.notify();
                }
            }),
            cx.subscribe_in(&start_input, window, Self::on_window_field),
            cx.subscribe_in(&points_input, window, Self::on_window_field),
            cx.subscribe_in(
                &rename_input,
                window,
                |this, input, event, _, cx| match event {
                    InputEvent::Submitted | InputEvent::Blurred => {
                        if let Some(id) = this.renaming_tab.take() {
                            let title = input.read(cx).text().to_owned();
                            this.state.rename_tab(id, &title);
                        }
                        cx.notify();
                    }
                    InputEvent::Cancelled => {
                        this.renaming_tab = None;
                        cx.notify();
                    }
                    InputEvent::Changed => {}
                },
            ),
            cx.observe_window_appearance(window, |_, window, cx| {
                cx.set_global(Theme::for_appearance(window.appearance()));
                cx.notify();
            }),
        ];

        let mut view = Self {
            state: AppState::new(),
            settings: Settings::load(),
            reader: Arc::new(Mutex::new(None)),
            generation: 0,
            loading: Loading::default(),
            modal: None,
            popup: None,
            collapsed_groups: HashSet::new(),
            show_file_properties: false,
            show_channel_metadata: true,
            chart: ChartState::default(),
            filter_input,
            start_input,
            points_input,
            rename_input,
            renaming_tab: None,
            draft_start: 0,
            scrub_anchor: None,
            scrubber_bounds: Default::default(),
            table_scroll: UniformListScrollHandle::new(),
            table_hscroll: gpui::ScrollHandle::new(),
            table_vbar_drag: Default::default(),
            table_hbar_drag: Default::default(),
            title_bar_drag: Default::default(),
            sidebar_scroll: UniformListScrollHandle::new(),
            sidebar_scrollbar_drag: Default::default(),
            focus_handle: cx.focus_handle(),
            window_title: String::new(),
            load_task: None,
            index_task: None,
            ticker: None,
            _subscriptions: subscriptions,
        };
        view.sync_window_fields(cx);
        view
    }

    pub fn theme(cx: &App) -> Theme {
        *cx.global::<Theme>()
    }

    // MARK: opening files

    pub fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(open_prompt_options());
        cx.spawn(async move |this, cx| match paths.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |this, cx| this.open_file(path, cx)).ok();
                }
            }
            Ok(Err(error)) => {
                this.update(cx, |this, cx| {
                    this.show_error(&tdms::Error::Io(error.to_string()), cx)
                })
                .ok();
            }
            _ => {}
        })
        .detach();
    }

    pub fn open_recent(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(path) = self.settings.recent_files.get(index).cloned() else {
            return;
        };
        if !path.exists() {
            // A remembered file can have moved or been deleted since; drop it and say so.
            self.settings.forget(&path);
            self.settings.save();
            update_menus(&self.settings, cx);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.show_error(
                &tdms::Error::Io(format!(
                    "{name} could not be found. It may have been moved or deleted."
                )),
                cx,
            );
            return;
        }
        self.open_file(path, cx);
    }

    pub fn clear_recent(&mut self, cx: &mut Context<Self>) {
        self.settings.recent_files.clear();
        self.settings.save();
        update_menus(&self.settings, cx);
        cx.notify();
    }

    /// Opens a file: indexes its head, shows the channel list, then finishes the
    /// index in the background.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.loading.active = true;
        self.loading.opening = true;
        self.loading.indicator = true; // opening is never instant
        self.loading.status = "Reading file…".into();
        self.loading.set_progress(0.0);
        self.modal = None;
        self.popup = None;
        self.state.begin_open();
        self.chart = ChartState::default();
        self.collapsed_groups.clear();
        self.filter_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.sync_window_fields(cx);
        self.load_task = None;
        self.index_task = None;
        self.start_ticker(cx);
        cx.notify();

        let shared = self.reader.clone();
        let progress = self.loading.progress.clone();
        self.load_task = Some(cx.spawn(async move |this, cx| {
            let opened = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move {
                        let reader = TdmsReader::open(&path, &mut |f| {
                            progress.store(f.to_bits(), Ordering::Relaxed)
                        })?;
                        let model = reader.file_model();
                        *shared.lock().unwrap() = Some(OpenFile { generation, reader });
                        Ok::<_, tdms::Error>(model)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading.active = false;
                this.loading.opening = false;
                this.loading.indicator = false;
                this.loading.status.clear();
                match opened {
                    Ok(model) => {
                        this.state.set_file(model);
                        // Only after it parsed: a file that failed to open is not worth remembering.
                        this.settings.remember(&path);
                        this.settings.save();
                        update_menus(&this.settings, cx);
                        this.start_background_indexing(generation, cx);
                        this.load_selected(cx);
                    }
                    Err(error) => this.show_error(&error, cx),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Completes indexing behind the UI in slices, then swaps in the exact model.
    fn start_background_indexing(&mut self, generation: u64, cx: &mut Context<Self>) {
        let shared = self.reader.clone();
        self.index_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let shared = shared.clone();
                let step = cx
                    .background_executor()
                    .spawn(async move {
                        let mut guard = shared.lock().unwrap();
                        let open = guard.as_mut().filter(|o| o.generation == generation)?;
                        if open.reader.is_complete() {
                            return Some(Ok(true));
                        }
                        Some(
                            open.reader
                                .advance(BACKGROUND_SLICE, &mut |_| {})
                                .map(|_| open.reader.is_complete()),
                        )
                    })
                    .await;
                match step {
                    Some(Ok(true)) => break,
                    Some(Ok(false)) => continue,
                    _ => return, // another file was opened, or the walk failed
                }
            }
            let shared = shared.clone();
            let model = cx
                .background_executor()
                .spawn(async move {
                    let guard = shared.lock().unwrap();
                    guard
                        .as_ref()
                        .filter(|o| o.generation == generation)
                        .map(|o| o.reader.file_model())
                })
                .await;
            if let Some(model) = model {
                this.update(cx, |this, cx| {
                    if this.generation == generation {
                        this.state.refresh_file(model);
                        cx.notify();
                    }
                })
                .ok();
            }
        }));
    }

    // MARK: reading channels

    /// Reads every selected channel that has no data for the current window yet.
    pub fn load_selected(&mut self, cx: &mut Context<Self>) {
        if self.state.file.is_none() {
            return;
        }
        let ids = self.state.channels_to_load();
        if ids.is_empty() {
            return;
        }
        let Some(file) = &self.state.file else { return };
        let names: Vec<String> = ids
            .iter()
            .map(|id| {
                file.channel(*id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default()
            })
            .collect();
        let (start, count) = self.state.window();
        let generation = self.generation;
        if !self.loading.active {
            self.loading.active = true;
            self.loading.set_progress(0.0);
            self.start_ticker(cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOAD_INDICATOR_DELAY).await;
                this.update(cx, |this, cx| {
                    if this.loading.active {
                        this.loading.indicator = true;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }

        let shared = self.reader.clone();
        let progress = self.loading.progress.clone();
        self.load_task = Some(cx.spawn(async move |this, cx| {
            let total = ids.len();
            for (ordinal, (id, name)) in ids.into_iter().zip(names).enumerate() {
                this.update(cx, |this, cx| {
                    this.loading.status = if total > 1 {
                        format!("Loading \"{name}\" ({} of {total})…", ordinal + 1)
                    } else {
                        format!("Loading \"{name}\"…")
                    };
                    cx.notify();
                })
                .ok();
                let shared = shared.clone();
                let progress = progress.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let mut guard = shared.lock().unwrap();
                        let open = guard
                            .as_mut()
                            .filter(|o| o.generation == generation)
                            .ok_or(tdms::Error::Unavailable)?;
                        open.reader.read_channel(id, start, count, &mut |f| {
                            let overall = (ordinal as f64 + f) / total as f64;
                            progress.store(overall.to_bits(), Ordering::Relaxed);
                        })
                    })
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.generation != generation {
                            return false;
                        }
                        match result {
                            Ok(window) => this.state.store(start, count, window),
                            Err(error) => this.show_error(&error, cx),
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                if !this.loading.opening {
                    this.loading.active = false;
                    this.loading.indicator = false;
                    this.loading.status.clear();
                    this.loading.set_progress(0.0);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Repaints while something is loading so the progress bar moves.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let active = this
                .update(cx, |this, cx| {
                    cx.notify();
                    this.loading.active
                })
                .unwrap_or(false);
            if !active {
                break;
            }
        }));
    }

    // MARK: selection and window

    pub fn toggle_channel(&mut self, id: ChannelId, cx: &mut Context<Self>) {
        self.state.toggle_channel(id);
        self.load_selected(cx);
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.state.select_all();
        self.load_selected(cx);
        cx.notify();
    }

    pub fn deselect_all(&mut self, cx: &mut Context<Self>) {
        self.state.deselect_all();
        cx.notify();
    }

    pub fn activate_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        self.state.activate_tab(id);
        self.load_selected(cx);
        cx.notify();
    }

    /// Reloads after the read window changed.
    pub fn window_changed(&mut self, cx: &mut Context<Self>) {
        self.sync_window_fields(cx);
        self.load_selected(cx);
        cx.notify();
    }

    /// Pulls the model's window into the Start/Points fields and the scrubber.
    pub fn sync_window_fields(&mut self, cx: &mut Context<Self>) {
        let (start, count) = (self.state.read_start, self.state.read_count);
        self.draft_start = start;
        self.start_input
            .update(cx, |input, cx| input.set_text(start.to_string(), cx));
        self.points_input
            .update(cx, |input, cx| input.set_text(count.to_string(), cx));
    }

    fn on_window_field(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submitted | InputEvent::Blurred => self.commit_window_fields(cx),
            InputEvent::Cancelled => self.sync_window_fields(cx),
            InputEvent::Changed => {}
        }
    }

    /// Parses the typed window and applies it. Committing an unchanged window is a
    /// no-op, so tabbing through a field does not re-read anything.
    pub fn commit_window_fields(&mut self, cx: &mut Context<Self>) {
        let digits = |text: &str| -> Option<usize> {
            text.chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        };
        let start = digits(self.start_input.read(cx).text()).unwrap_or(self.state.read_start);
        let count = digits(self.points_input.read(cx).text())
            .unwrap_or(self.state.read_count)
            .max(1);
        if self.state.commit_window(start, count) {
            self.window_changed(cx);
        } else {
            self.sync_window_fields(cx);
        }
    }

    // MARK: chart

    /// Series for the plotted (selected and filtered) channels that have data.
    pub fn chart_series(&self, cx: &App) -> Vec<Series> {
        let theme = Self::theme(cx);
        let plotted = self.state.filtered_selected_channels();
        // Placed among all of them, so nothing shifts as the rest finish loading.
        plotted
            .iter()
            .zip(placements(&plotted))
            .filter_map(|(c, placement)| {
                let data = self.state.channel_data.get(&c.id)?.clone();
                (!data.values.is_empty()).then(|| Series {
                    label: self.state.chart_label(c, &plotted),
                    color: theme.series(c.color_index),
                    data,
                    placement,
                })
            })
            .collect()
    }

    pub fn chart_domains(
        &self,
        cx: &App,
    ) -> (Vec<Series>, Option<chart::Domain>, Option<chart::Domain>) {
        let series = self.chart_series(cx);
        let x = chart::full_x_domain(&series);
        let y = chart::full_y_domain(&series);
        (series, x, y)
    }

    pub fn zoom(&mut self, action: ZoomAction, cx: &mut Context<Self>) {
        if self.state.view_mode() != ViewMode::Graph {
            return;
        }
        let (_, x, y) = self.chart_domains(cx);
        let Some(x) = x else { return };
        let before = self.chart.viewport();
        match action {
            ZoomAction::In => self.chart.zoom_in(x),
            ZoomAction::Out => self.chart.zoom_out(x),
            ZoomAction::Reset => self.chart.reset(Some(x), y),
        }
        self.chart.record_undo(before);
        cx.notify();
    }

    /// Steps back (or, with `redo`, forward again) through the graph's zooms and pans.
    pub fn undo_zoom(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.state.view_mode() != ViewMode::Graph {
            return;
        }
        let (_, x, y) = self.chart_domains(cx);
        let Some(x) = x else { return };
        let changed = if redo {
            self.chart.redo(x, y)
        } else {
            self.chart.undo(x, y)
        };
        if changed {
            cx.notify();
        }
    }

    pub fn set_chart_style(&mut self, style: ChartStyle, cx: &mut Context<Self>) {
        self.settings.chart_style = style;
        self.settings.save();
        self.popup = None;
        cx.notify();
    }

    /// Chooses what dragging on the plot does. Any drag in progress is dropped.
    pub fn set_chart_tool(&mut self, tool: ChartTool, cx: &mut Context<Self>) {
        self.settings.chart_tool = tool;
        self.settings.save();
        self.chart.drag_start = None;
        self.chart.drag_current = None;
        self.chart.pan_start = None;
        cx.notify();
    }

    pub fn set_zoom_direction(&mut self, direction: ZoomDirection, cx: &mut Context<Self>) {
        self.settings.zoom_direction = direction;
        self.settings.save();
        cx.notify();
    }

    pub fn set_zoom_mode(&mut self, mode: ZoomMode, cx: &mut Context<Self>) {
        self.settings.zoom_mode = mode;
        self.settings.save();
        self.popup = None;
        cx.notify();
    }

    pub fn set_time_zone(&mut self, zone: TimeZone, cx: &mut Context<Self>) {
        self.settings.time_zone = zone;
        self.settings.save();
        self.popup = None;
        cx.notify();
    }

    pub fn set_row_label(&mut self, label: RowLabel, cx: &mut Context<Self>) {
        self.settings.row_label = label;
        self.settings.save();
        self.popup = None;
        cx.notify();
    }

    pub fn toggle_cursor(&mut self, cx: &mut Context<Self>) {
        self.settings.cursor_enabled = !self.settings.cursor_enabled;
        if !self.settings.cursor_enabled {
            self.chart.cursor_x = None;
        }
        self.settings.save();
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.settings.inspector_shown = !self.settings.inspector_shown;
        self.settings.save();
        cx.notify();
    }

    // MARK: export

    /// Writes the selected channels over the current read window to CSV.
    pub fn export_csv(&mut self, cx: &mut Context<Self>) {
        let Some(file) = &self.state.file else { return };
        let channels: Vec<&ChannelModel> = self.state.selected_channels();
        let text =
            tdms::csv::export(&channels, &self.state.channel_data, self.settings.time_zone) + "\n";
        let directory = file
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let target = cx.prompt_for_new_path(&directory, Some("tdms-export.csv"));
        cx.spawn(async move |this, cx| {
            let result = match target.await {
                Ok(Ok(Some(path))) => std::fs::write(&path, text).map_err(|e| e.to_string()),
                Ok(Ok(None)) | Err(_) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
            };
            if let Err(message) = result {
                this.update(cx, |this, cx| {
                    this.show_error(&tdms::Error::Io(message), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    // MARK: messages

    pub fn show_error(&mut self, error: &tdms::Error, cx: &mut Context<Self>) {
        self.modal = Some(Modal {
            title: "Error".into(),
            message: error.to_string(),
            detail: error.recovery_suggestion().map(str::to_owned),
            link: None,
        });
        cx.notify();
    }

    pub fn show_about(&mut self, cx: &mut Context<Self>) {
        self.modal = Some(Modal {
            title: "TDMSee".into(),
            message: format!("Version {}", env!("CARGO_PKG_VERSION")),
            detail: Some(
                "Reads and visualizes National Instruments TDMS files. Built with GPUI.".into(),
            ),
            link: Some(REPOSITORY_URL),
        });
        cx.notify();
    }

    pub fn file(&self) -> Option<&FileModel> {
        self.state.file.as_ref()
    }
}

#[derive(Clone, Copy)]
pub enum ZoomAction {
    In,
    Out,
    Reset,
}

/// The file picker behind the Open command.
pub fn open_prompt_options() -> PathPromptOptions {
    PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open".into()),
    }
}

/// Builds the menu bar (native on macOS). Rebuilt when Open Recent changes.
pub fn update_menus(settings: &Settings, cx: &mut App) {
    let mut recent: Vec<MenuItem> = settings
        .recent_files
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            MenuItem::action(name, OpenRecent { index })
        })
        .collect();
    if !recent.is_empty() {
        recent.push(MenuItem::separator());
        recent.push(MenuItem::action("Clear Menu", ClearRecent));
    }
    cx.set_menus(vec![
        Menu {
            name: "TDMSee".into(),
            disabled: false,
            items: vec![
                MenuItem::action("About TDMSee", About),
                MenuItem::separator(),
                MenuItem::action("Quit TDMSee", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Open…", Open),
                MenuItem::submenu(Menu {
                    name: "Open Recent".into(),
                    disabled: false,
                    items: recent,
                }),
                MenuItem::separator(),
                MenuItem::action("Export CSV…", ExportCsv),
            ],
        },
        Menu {
            name: "View".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Table", ShowTable),
                MenuItem::action("Graph", ShowGraph),
                MenuItem::separator(),
                MenuItem::action("Zoom Tool", ZoomTool),
                MenuItem::action("Pan Tool", PanTool),
                MenuItem::separator(),
                MenuItem::action("Zoom In", ZoomIn),
                MenuItem::action("Zoom Out", ZoomOut),
                MenuItem::action("Reset Zoom", ResetZoom),
                MenuItem::action("Undo Zoom", UndoZoom),
                MenuItem::action("Redo Zoom", RedoZoom),
                MenuItem::separator(),
                MenuItem::action("Cursor", ToggleCursor),
                MenuItem::submenu(Menu {
                    name: "Chart Style".into(),
                    disabled: false,
                    items: vec![
                        MenuItem::action("Line", ChartStyleLine),
                        MenuItem::action("Points", ChartStylePoints),
                        MenuItem::action("Line + Points", ChartStyleLineAndPoints),
                    ],
                }),
                MenuItem::submenu(Menu {
                    name: "Zoom Mode".into(),
                    disabled: false,
                    items: vec![
                        MenuItem::action("X-Axis Only", ZoomModeXOnly),
                        MenuItem::action("X and Y", ZoomModeXAndY),
                    ],
                }),
                MenuItem::separator(),
                MenuItem::submenu(Menu {
                    name: "Table Rows".into(),
                    disabled: false,
                    items: vec![
                        MenuItem::action(RowLabel::Index.label(), RowLabelIndex),
                        MenuItem::action(RowLabel::ElapsedTime.label(), RowLabelElapsedTime),
                        MenuItem::action(RowLabel::DateTime.label(), RowLabelDateTime),
                    ],
                }),
                MenuItem::submenu(Menu {
                    name: "Time Zone".into(),
                    disabled: false,
                    items: vec![
                        MenuItem::action(TimeZone::Utc.label(), TimeZoneUtc),
                        MenuItem::action(TimeZone::Local.label(), TimeZoneLocal),
                    ],
                }),
                MenuItem::action("Show/Hide Inspector", ToggleInspector),
            ],
        },
        Menu {
            name: "Window".into(),
            disabled: false,
            items: vec![
                MenuItem::action("New Analysis Tab", AddTab),
                MenuItem::separator(),
                MenuItem::action("Previous Window", PreviousWindow),
                MenuItem::action("Next Window", NextWindow),
                MenuItem::action("Apply Read Window", ApplyWindow),
            ],
        },
        Menu {
            name: "Help".into(),
            disabled: false,
            items: vec![MenuItem::action("TDMSee Help", Help)],
        },
    ]);
}
