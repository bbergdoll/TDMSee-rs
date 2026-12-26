//! The graph view's viewport and drawing: a port of the Swift `TDMSUnitChart`.
//!
//! `scroll_x` and `visible_x_length` describe the x window and `visible_y` the y
//! window; every zoom and pan path writes to them and the painter reads them.
//! Zooming refuses to go past 0.5% of the full extent, as in the Swift app.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    fill, point, px, size, App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point,
    SharedString, TextAlign, TextRun, Window,
};
use tdms::{ChannelId, ChannelWindow};

use crate::settings::{ChartStyle, ZoomMode};
use crate::state::Placement;
use crate::theme::{with_alpha, Theme};

/// Share of the data's y-range left clear above and below it in the default view.
const Y_HEADROOM: f64 = 0.05;
/// Smallest window, as a share of the full extent (along x, of the shortest channel).
const MIN_ZOOM: f64 = 0.005;
/// Scroll events closer together than this are one undo step.
const SCROLL_UNDO_GAP: Duration = Duration::from_millis(500);
/// How many zoom and pan steps Undo Zoom can go back.
const UNDO_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Domain {
    pub min: f64,
    pub max: f64,
}

impl Domain {
    pub fn length(&self) -> f64 {
        self.max - self.min
    }
}

/// One plotted channel.
#[derive(Clone)]
pub struct Series {
    pub label: String,
    pub color: Hsla,
    pub data: Arc<ChannelWindow>,
    pub placement: Placement,
}

impl Series {
    fn has_times(&self) -> bool {
        self.data
            .times
            .as_ref()
            .is_some_and(|t| t.len() == self.data.values.len())
    }

    fn x(&self, i: usize) -> f64 {
        match &self.data.times {
            Some(times) if times.len() == self.data.values.len() => {
                self.placement.offset + times[i]
            }
            _ => i as f64,
        }
    }

    /// Value at `x`, linearly interpolated between neighbouring samples.
    pub fn y_at(&self, x: f64) -> Option<f64> {
        let n = self.data.values.len();
        if n == 0 || x < self.x(0) || x > self.x(n - 1) {
            return None;
        }
        let upper = partition(n, |i| self.x(i) < x);
        if upper == 0 {
            return Some(self.data.values[0]);
        }
        if upper >= n {
            return Some(self.data.values[n - 1]);
        }
        let (x0, x1) = (self.x(upper - 1), self.x(upper));
        let (y0, y1) = (self.data.values[upper - 1], self.data.values[upper]);
        if x1 == x0 {
            return Some(y0);
        }
        Some(y0 + (x - x0) / (x1 - x0) * (y1 - y0))
    }
}

/// First index in `0..n` for which `pred` is false (pred must be monotonic).
fn partition(n: usize, pred: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if pred(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Full x extent from the raw data (it does not shrink when zoomed in).
pub fn full_x_domain(series: &[Series]) -> Option<Domain> {
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for s in series {
        let n = s.data.values.len();
        if n == 0 {
            continue;
        }
        min = min.min(s.x(0));
        max = max.max(s.x(n - 1));
    }
    (min.is_finite() && max.is_finite() && max > min).then_some(Domain { min, max })
}

/// Length of the shortest channel that has one. Channels recorded far apart make the
/// full extent mostly gap, so how far to zoom in goes by this instead.
pub fn shortest_x_extent(series: &[Series]) -> Option<f64> {
    series
        .iter()
        .filter(|s| !s.data.values.is_empty())
        .map(|s| s.x(s.data.values.len() - 1) - s.x(0))
        .filter(|length| *length > 0.0)
        .min_by(f64::total_cmp)
}

/// Full y extent with headroom, so peaks are not flattened against the edges.
pub fn full_y_domain(series: &[Series]) -> Option<Domain> {
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for s in series {
        for &v in &s.data.values {
            if v.is_finite() {
                min = min.min(v);
                max = max.max(v);
            }
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return None;
    }
    if max == min {
        let delta = (max.abs() * 0.01).max(1e-9);
        return Some(Domain {
            min: min - delta,
            max: max + delta,
        });
    }
    let pad = (max - min) * Y_HEADROOM;
    Some(Domain {
        min: min - pad,
        max: max + pad,
    })
}

/// Normalises bounds into a safe, non-degenerate range.
pub fn normalized(lower: f64, upper: f64, fallback: Domain) -> Domain {
    if !lower.is_finite() || !upper.is_finite() {
        return fallback;
    }
    let (mut lo, mut hi) = if lower > upper {
        (upper, lower)
    } else {
        (lower, upper)
    };
    let min_span = (fallback.length().max(1e-9) * 1e-9).max(1e-12);
    if hi - lo < min_span {
        let mid = (lo + hi) * 0.5;
        lo = mid - min_span * 0.5;
        hi = mid + min_span * 0.5;
    }
    if !lo.is_finite() || !hi.is_finite() || lo > hi {
        return fallback;
    }
    Domain { min: lo, max: hi }
}

/// What is on screen: everything a zoom or pan changes, and an undo restores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub visible_x_length: Option<f64>,
    pub scroll_x: f64,
    pub visible_y: Option<Domain>,
}

/// Where a pan drag began, so the view tracks the pointer exactly rather than
/// accumulating rounding error over many small moves.
#[derive(Clone, Copy, Debug)]
pub struct PanStart {
    pub position: Point<Pixels>,
    pub scroll_x: f64,
    pub visible_y: Option<Domain>,
    /// The whole view when the drag began, recorded as one undo step on release.
    pub viewport: Viewport,
}

#[derive(Default)]
pub struct ChartState {
    pub visible_x_length: Option<f64>,
    pub scroll_x: f64,
    pub visible_y: Option<Domain>,
    pub cursor_x: Option<f64>,
    /// Zoom tool: where the rubber band was pressed, and where it is now.
    pub drag_start: Option<Point<Pixels>>,
    pub drag_current: Option<Point<Pixels>>,
    /// Pan tool: the view and pointer position when the drag began.
    pub pan_start: Option<PanStart>,
    /// Where the plot area was last drawn, for converting pointer positions.
    pub plot_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Extent of the shortest plotted channel (see [`shortest_x_extent`]).
    pub shortest_x: Option<f64>,
    /// The data's extent at the last [`Self::sync`].
    synced: (Option<Domain>, Option<Domain>),
    /// The plotted channels the viewport was set up for.
    pub identity: Vec<ChannelId>,
    /// Views to go back to with Undo Zoom, oldest first, and forward to with Redo.
    undo_stack: Vec<Viewport>,
    redo_stack: Vec<Viewport>,
    /// When the last scroll recorded an undo step, so a burst of scrolling is one.
    last_scroll_undo: Option<Instant>,
}

impl ChartState {
    /// Resets the viewport when the set of plotted channels changes, and keeps it
    /// inside the data when the data changes. A view of everything still shows
    /// everything as more channels finish loading.
    pub fn sync(&mut self, identity: Vec<ChannelId>, x: Option<Domain>, y: Option<Domain>) {
        let (last_x, last_y) = std::mem::replace(&mut self.synced, (x, y));
        if identity != self.identity {
            self.identity = identity;
            self.reset(x, y);
            self.cursor_x = None;
            // The history describes views of channels that are no longer plotted.
            self.clear_history();
            return;
        }
        let Some(x) = x else {
            self.visible_x_length = None;
            self.visible_y = None;
            self.scroll_x = 0.0;
            return;
        };
        if last_x.is_some_and(|last| self.visible_x(last) == last) {
            self.visible_x_length = None;
        }
        if last_y.is_some() && self.visible_y == last_y {
            self.visible_y = None;
        }
        match self.visible_x_length {
            None => {
                self.visible_x_length = Some(x.length());
                self.scroll_x = x.min;
            }
            Some(len) => self.visible_x_length = Some(len.min(x.length())),
        }
        // A cursor left behind by a window that moved on means nothing here.
        if self.cursor_x.is_some_and(|c| c < x.min || c > x.max) {
            self.cursor_x = None;
        }
        match y {
            Some(y) if self.visible_y.is_none() => self.visible_y = Some(y),
            Some(y) => self.clamp_y(y),
            None => self.visible_y = None,
        }
        self.clamp_scroll_x(x);
    }

    pub fn reset(&mut self, x: Option<Domain>, y: Option<Domain>) {
        match x {
            Some(x) => {
                self.visible_x_length = Some(x.length());
                self.scroll_x = x.min;
            }
            None => {
                self.visible_x_length = None;
                self.scroll_x = 0.0;
            }
        }
        self.visible_y = y;
    }

    pub fn viewport(&self) -> Viewport {
        Viewport {
            visible_x_length: self.visible_x_length,
            scroll_x: self.scroll_x,
            visible_y: self.visible_y,
        }
    }

    fn set_viewport(&mut self, view: Viewport) {
        self.visible_x_length = view.visible_x_length;
        self.scroll_x = view.scroll_x;
        self.visible_y = view.visible_y;
    }

    /// Records `before` as an undo step if the view has changed since, and drops
    /// anything Redo could have restored.
    pub fn record_undo(&mut self, before: Viewport) {
        self.last_scroll_undo = None;
        self.push_undo(before);
    }

    /// Like [`Self::record_undo`], but a run of scroll events less than
    /// [`SCROLL_UNDO_GAP`] apart makes a single step.
    pub fn record_scroll_undo(&mut self, before: Viewport, now: Instant) {
        let continues = self
            .last_scroll_undo
            .is_some_and(|last| now.saturating_duration_since(last) < SCROLL_UNDO_GAP);
        self.last_scroll_undo = Some(now);
        if !continues {
            self.push_undo(before);
        }
    }

    fn push_undo(&mut self, before: Viewport) {
        if before == self.viewport() {
            return;
        }
        if self.undo_stack.len() == UNDO_LIMIT {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(before);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Goes back to the view before the last zoom or pan. Returns false when there
    /// is nothing to undo.
    pub fn undo(&mut self, x: Domain, y: Option<Domain>) -> bool {
        let Some(view) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.viewport());
        self.restore(view, x, y);
        true
    }

    /// Reapplies the last undone zoom or pan. Returns false when there is nothing
    /// to redo.
    pub fn redo(&mut self, x: Domain, y: Option<Domain>) -> bool {
        let Some(view) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.viewport());
        self.restore(view, x, y);
        true
    }

    /// Puts back a recorded view, kept inside the data, which may have been re-read
    /// since it was recorded.
    fn restore(&mut self, view: Viewport, x: Domain, y: Option<Domain>) {
        self.set_viewport(view);
        self.last_scroll_undo = None;
        self.pan_start = None;
        self.drag_start = None;
        self.drag_current = None;
        if let Some(length) = self.visible_x_length {
            self.visible_x_length = Some(length.min(x.length()));
        }
        self.clamp_scroll_x(x);
        match y {
            Some(y) => self.clamp_y(y),
            None => self.visible_y = None,
        }
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_scroll_undo = None;
    }

    pub fn visible_x(&self, x: Domain) -> Domain {
        let length = self.visible_x_length.unwrap_or(x.length()).min(x.length());
        normalized(self.scroll_x, self.scroll_x + length, x)
    }

    pub fn visible_y_range(&self, y: Domain) -> Domain {
        let v = self.visible_y.unwrap_or(y);
        normalized(v.min, v.max, y)
    }

    /// `share` of the shortest channel, the least that zooming along x can show.
    fn least_x_length(&self, x: Domain, share: f64) -> f64 {
        self.shortest_x.unwrap_or(x.length()).min(x.length()) * share
    }

    fn clamp_scroll_x(&mut self, x: Domain) {
        let length = self.visible_x_length.unwrap_or(x.length());
        let max_start = x.min.max(x.max - length);
        self.scroll_x = self.scroll_x.clamp(x.min, max_start);
    }

    fn clamp_y(&mut self, y: Domain) {
        let Some(current) = self.visible_y else {
            self.visible_y = Some(y);
            return;
        };
        let span = current.length().max(y.length() * MIN_ZOOM).min(y.length());
        let center = (current.min + current.max) * 0.5;
        let (mut lo, mut hi) = (center - span * 0.5, center + span * 0.5);
        if lo < y.min {
            hi += y.min - lo;
            lo = y.min;
        }
        if hi > y.max {
            lo -= hi - y.max;
            hi = y.max;
        }
        self.visible_y = Some(normalized(lo.max(y.min), hi.min(y.max), y));
    }

    /// Halves the visible x window around its centre (down to 1% of the shortest
    /// channel).
    pub fn zoom_in(&mut self, x: Domain) {
        let current = self.visible_x_length.unwrap_or(x.length());
        let center = self.scroll_x + current * 0.5;
        let length = (current * 0.5).max(self.least_x_length(x, 0.01));
        self.visible_x_length = Some(length);
        self.scroll_x = center - length * 0.5;
        self.clamp_scroll_x(x);
    }

    pub fn zoom_out(&mut self, x: Domain) {
        let current = self.visible_x_length.unwrap_or(x.length());
        let center = self.scroll_x + current * 0.5;
        let length = (current * 2.0).min(x.length());
        self.visible_x_length = Some(length);
        self.scroll_x = center - length * 0.5;
        self.clamp_scroll_x(x);
    }

    /// Value under a pointer position, from the last drawn plot area.
    pub fn value_at(&self, position: Point<Pixels>, x: Domain, y: Domain) -> Option<(f64, f64)> {
        let plot = self.plot_bounds.get()?;
        let (vx, vy) = (self.visible_x(x), self.visible_y_range(y));
        let fx = f64::from(f32::from(position.x - plot.left()) / f32::from(plot.size.width));
        let fy = f64::from(f32::from(position.y - plot.top()) / f32::from(plot.size.height));
        Some((vx.min + fx * vx.length(), vy.max - fy * vy.length()))
    }

    /// Zooms to the dragged rectangle. In x-only mode its height is ignored.
    pub fn zoom_to_selection(
        &mut self,
        a: Point<Pixels>,
        b: Point<Pixels>,
        x: Domain,
        y: Domain,
        mode: ZoomMode,
    ) {
        let (Some((ax, ay)), Some((bx, by))) = (self.value_at(a, x, y), self.value_at(b, x, y))
        else {
            return;
        };
        let (lo, hi) = (ax.min(bx), ax.max(bx));
        self.visible_x_length = Some(
            (hi - lo)
                .max(self.least_x_length(x, MIN_ZOOM))
                .min(x.length()),
        );
        self.scroll_x = lo;
        self.clamp_scroll_x(x);
        if mode == ZoomMode::XAndY {
            self.visible_y = Some(normalized(ay.min(by), ay.max(by), y));
            self.clamp_y(y);
        }
    }

    /// Where a pointer position falls in the last drawn plot area, as fractions
    /// from its left and top edges, clamped to the plot.
    pub fn fraction_at(&self, position: Point<Pixels>) -> Option<(f64, f64)> {
        let plot = self.plot_bounds.get()?;
        let fx = f32::from(position.x - plot.left()) / f32::from(plot.size.width);
        let fy = f32::from(position.y - plot.top()) / f32::from(plot.size.height);
        Some((f64::from(fx).clamp(0., 1.), f64::from(fy).clamp(0., 1.)))
    }

    /// Zooms by `factor` (above 1 zooms in, below 1 out), keeping the value at
    /// plot fraction `(fx, fy)` where it is on screen: the point under a click or
    /// the scroll wheel stays put. In x-only mode the y range is left alone.
    pub fn zoom_at(
        &mut self,
        factor: f64,
        (fx, fy): (f64, f64),
        x: Domain,
        y: Domain,
        mode: ZoomMode,
    ) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let vx = self.visible_x(x);
        let anchor_x = vx.min + fx * vx.length();
        let length = (vx.length() / factor).clamp(self.least_x_length(x, MIN_ZOOM), x.length());
        self.visible_x_length = Some(length);
        self.scroll_x = anchor_x - fx * length;
        self.clamp_scroll_x(x);
        if mode == ZoomMode::XAndY {
            let vy = self.visible_y_range(y);
            let anchor_y = vy.max - fy * vy.length();
            let span = (vy.length() / factor).clamp(y.length() * MIN_ZOOM, y.length());
            let max = anchor_y + fy * span;
            self.visible_y = Some(normalized(max - span, max, y));
            self.shift_y_within(0., y);
        }
    }

    /// Starts a pan drag at `position`.
    pub fn begin_pan(&mut self, position: Point<Pixels>) {
        self.pan_start = Some(PanStart {
            position,
            scroll_x: self.scroll_x,
            visible_y: self.visible_y,
            viewport: self.viewport(),
        });
    }

    /// Moves the view so the data under the pointer when the drag began follows
    /// it, without leaving the data's extent.
    pub fn pan_to(&mut self, position: Point<Pixels>, x: Domain, y: Domain) {
        let (Some(start), Some(plot)) = (self.pan_start, self.plot_bounds.get()) else {
            return;
        };
        let dx = f64::from(f32::from(position.x - start.position.x) / f32::from(plot.size.width));
        let dy = f64::from(f32::from(position.y - start.position.y) / f32::from(plot.size.height));
        let x_length = self.visible_x(x).length();
        self.scroll_x = start.scroll_x - dx * x_length;
        self.clamp_scroll_x(x);
        self.visible_y = start.visible_y;
        let y_span = self.visible_y_range(y).length();
        // Dragging down shows higher values: screen y grows downwards.
        self.shift_y_within(dy * y_span, y);
    }

    /// Moves the view along x by `fraction` of the visible width (positive moves
    /// later in the data).
    pub fn scroll_by(&mut self, fraction: f64, x: Domain) {
        let length = self.visible_x(x).length();
        self.scroll_x += fraction * length;
        self.clamp_scroll_x(x);
    }

    /// Shifts the visible y range by `delta`, keeping it inside the data.
    fn shift_y_within(&mut self, delta: f64, y: Domain) {
        let current = self.visible_y.unwrap_or(y);
        let (mut lo, mut hi) = (current.min + delta, current.max + delta);
        if lo < y.min {
            hi += y.min - lo;
            lo = y.min;
        }
        if hi > y.max {
            lo -= hi - y.max;
            hi = y.max;
        }
        self.visible_y = Some(normalized(lo.max(y.min), hi.min(y.max), y));
    }
}

/// Everything the painter needs for one frame.
pub struct Frame {
    pub series: Vec<Series>,
    pub x: Domain,
    pub y: Domain,
    pub style: ChartStyle,
    pub cursor_x: Option<f64>,
    pub selection: Option<(Point<Pixels>, Point<Pixels>)>,
    pub zoom_mode: ZoomMode,
    pub theme: Theme,
    pub plot_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

const LEFT_MARGIN: f32 = 64.;
const BOTTOM_MARGIN: f32 = 34.;
const TOP_MARGIN: f32 = 6.;
const RIGHT_MARGIN: f32 = 12.;

pub fn paint(frame: Frame, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let theme = frame.theme;
    let plot = Bounds::new(
        point(
            bounds.left() + px(LEFT_MARGIN),
            bounds.top() + px(TOP_MARGIN),
        ),
        size(
            (bounds.size.width - px(LEFT_MARGIN + RIGHT_MARGIN)).max(px(10.)),
            (bounds.size.height - px(TOP_MARGIN + BOTTOM_MARGIN)).max(px(10.)),
        ),
    );
    frame.plot_bounds.set(Some(plot));
    let (pw, ph) = (f32::from(plot.size.width), f32::from(plot.size.height));
    let to_px = |x: f64, y: f64| -> Point<Pixels> {
        let fx = ((x - frame.x.min) / frame.x.length()) as f32;
        let fy = ((frame.y.max - y) / frame.y.length()) as f32;
        point(plot.left() + px(fx * pw), plot.top() + px(fy * ph))
    };

    window.paint_quad(fill(plot, theme.background));

    // Grid and tick labels.
    for t in nice_ticks(frame.y.min, frame.y.max, (ph / 40.).max(2.) as usize) {
        let p = to_px(frame.x.min, t.value);
        window.paint_quad(fill(
            Bounds::new(point(plot.left(), p.y), size(plot.size.width, px(1.))),
            theme.grid,
        ));
        paint_text(
            window,
            cx,
            &t.label,
            point(plot.left() - px(6.), p.y - px(7.)),
            theme.muted,
            Align::Right,
        );
    }
    for t in nice_ticks(frame.x.min, frame.x.max, (pw / 90.).max(2.) as usize) {
        let p = to_px(t.value, frame.y.min);
        window.paint_quad(fill(
            Bounds::new(point(p.x, plot.top()), size(px(1.), plot.size.height)),
            theme.grid,
        ));
        paint_text(
            window,
            cx,
            &t.label,
            point(p.x, plot.bottom() + px(3.)),
            theme.muted,
            Align::Center,
        );
    }
    let x_title = if frame.series.iter().any(Series::has_times) {
        "Time (s)"
    } else {
        "Sample"
    };
    paint_text(
        window,
        cx,
        x_title,
        point(plot.left() + plot.size.width / 2., plot.bottom() + px(17.)),
        theme.muted,
        Align::Center,
    );
    window.paint_quad(gpui::outline(plot, theme.border, gpui::BorderStyle::Solid));

    window.with_content_mask(Some(ContentMask { bounds: plot }), |window| {
        for series in &frame.series {
            let points = decimate(series, frame.x, pw.max(1.) as usize);
            if frame.style.draws_lines() {
                // Paths are limited in vertex count, so long traces go out in
                // overlapping pieces.
                let mut start = 0;
                while start + 1 < points.len() {
                    let end = (start + 800).min(points.len());
                    let chunk = &points[start..end];
                    let mut builder = PathBuilder::stroke(px(1.5));
                    builder.move_to(to_px(chunk[0].0, chunk[0].1));
                    for &(x, y) in &chunk[1..] {
                        builder.line_to(to_px(x, y));
                    }
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, series.color);
                    }
                    start = end - 1;
                }
            }
            if frame.style.draws_points() {
                let r = if frame.style == ChartStyle::LineAndPoints {
                    2.0
                } else {
                    2.5
                };
                let step = (points.len() / 2000).max(1);
                for &(x, y) in points.iter().step_by(step) {
                    let c = to_px(x, y);
                    let b = Bounds::new(
                        point(c.x - px(r), c.y - px(r)),
                        size(px(2. * r), px(2. * r)),
                    );
                    window.paint_quad(fill(b, series.color).corner_radii(px(r)));
                }
            }
        }

        if let Some(cx_value) = frame.cursor_x {
            let p = to_px(cx_value, frame.y.min);
            let mut y = f32::from(plot.top());
            while y < f32::from(plot.bottom()) {
                let len = 4f32.min(f32::from(plot.bottom()) - y);
                window.paint_quad(fill(
                    Bounds::new(point(p.x, px(y)), size(px(1.), px(len))),
                    theme.muted,
                ));
                y += 8.;
            }
        }

        if let Some((a, b)) = frame.selection {
            let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
            let (y0, y1) = match frame.zoom_mode {
                ZoomMode::XAndY => (a.y.min(b.y), a.y.max(b.y)),
                ZoomMode::XAxisOnly => (plot.top(), plot.bottom()),
            };
            let rect = Bounds::from_corners(point(x0, y0), point(x1, y1));
            window.paint_quad(fill(rect, with_alpha(theme.accent, 0.15)));
            window.paint_quad(gpui::outline(
                rect,
                with_alpha(theme.accent, 0.6),
                gpui::BorderStyle::Solid,
            ));
        }
    });
}

/// Points to draw for a series: those inside the visible x window (plus one each
/// side so lines meet the edges), reduced to first/min/max/last per pixel column
/// when there are more points than pixels, so narrow peaks survive.
fn decimate(series: &Series, x: Domain, columns: usize) -> Vec<(f64, f64)> {
    let n = series.data.values.len();
    if n == 0 {
        return Vec::new();
    }
    let start = partition(n, |i| series.x(i) < x.min).saturating_sub(1);
    let end = (partition(n, |i| series.x(i) <= x.max) + 1).min(n);
    if end <= start {
        return Vec::new();
    }
    let values = &series.data.values;
    if end - start <= columns * 2 {
        return (start..end).map(|i| (series.x(i), values[i])).collect();
    }
    let mut out = Vec::with_capacity(columns * 4 + 2);
    let width = x.length() / columns as f64;
    let mut i = start;
    while i < end {
        let column = ((series.x(i) - x.min) / width).floor();
        let column_end = x.min + (column + 1.0) * width;
        let first = i;
        let (mut min_i, mut max_i) = (i, i);
        while i < end && series.x(i) < column_end {
            if values[i] < values[min_i] {
                min_i = i;
            }
            if values[i] > values[max_i] {
                max_i = i;
            }
            i += 1;
        }
        if i == first {
            i += 1; // non-monotonic x: always make progress
        }
        let last = i - 1;
        let mut picks = [first, min_i, max_i, last];
        picks.sort_unstable();
        let mut previous = usize::MAX;
        for p in picks {
            if p != previous {
                out.push((series.x(p), values[p]));
                previous = p;
            }
        }
    }
    out
}

pub struct Tick {
    pub value: f64,
    pub label: String,
}

/// Round tick values (1, 2, 5 × 10ⁿ) covering `[min, max]`.
pub fn nice_ticks(min: f64, max: f64, target: usize) -> Vec<Tick> {
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return Vec::new();
    }
    let raw = span / target.max(1) as f64;
    let magnitude = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * magnitude)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * magnitude);
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    let mut ticks = Vec::new();
    let mut v = (min / step).ceil() * step;
    while v <= max + step * 1e-9 && ticks.len() < 100 {
        let value = if v.abs() < step * 1e-9 { 0.0 } else { v };
        let label = if value != 0.0 && (value.abs() >= 1e7 || value.abs() < 1e-4) {
            format!("{value:.2e}")
        } else {
            format!("{value:.decimals$}")
        };
        ticks.push(Tick { value, label });
        v += step;
    }
    ticks
}

#[derive(Clone, Copy)]
enum Align {
    Right,
    Center,
}

fn paint_text(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    origin: Point<Pixels>,
    color: Hsla,
    align: Align,
) {
    let font = window.text_style().font();
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line =
        window
            .text_system()
            .shape_line(SharedString::from(text.to_owned()), px(11.), &[run], None);
    let x = match align {
        Align::Right => origin.x - line.width,
        Align::Center => origin.x - line.width / 2.,
    };
    line.paint(
        point(x, origin.y),
        px(14.),
        TextAlign::Left,
        None,
        window,
        cx,
    )
    .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(values: Vec<f64>, times: Option<Vec<f64>>) -> Series {
        Series {
            label: "s".into(),
            color: gpui::black(),
            data: Arc::new(ChannelWindow {
                values,
                times,
                ..Default::default()
            }),
            placement: Placement::default(),
        }
    }

    #[test]
    fn placement_moves_a_channel_along_x() {
        let first = series(vec![0.0, 1.0], Some(vec![0.0, 10.0]));
        let mut late = series(vec![0.0, 10.0, 20.0], Some(vec![0.0, 0.5, 1.0]));
        late.placement.offset = 86_400.0;
        assert_eq!(late.y_at(0.25), None, "not recording yet");
        assert_eq!(late.y_at(86_400.25), Some(5.0));

        let both = [first, late];
        let x = full_x_domain(&both).unwrap();
        assert_eq!((x.min, x.max), (0.0, 86_401.0));
        // A day apart, and still able to zoom in to the one-second channel.
        let mut c = ChartState {
            shortest_x: shortest_x_extent(&both),
            ..Default::default()
        };
        c.sync(vec![1, 2], Some(x), None);
        for _ in 0..40 {
            c.zoom_in(x);
        }
        assert_eq!(c.visible_x_length, Some(0.01));
    }

    #[test]
    fn a_full_view_grows_as_channels_load() {
        let x = |max| Some(Domain { min: 0.0, max });
        let y = |max| Some(Domain { min: -1.0, max });
        let mut c = ChartState::default();
        c.sync(vec![1, 2], x(10.0), y(1.0));
        c.sync(vec![1, 2], x(50.0), y(4.0));
        assert_eq!(c.visible_x(x(50.0).unwrap()), x(50.0).unwrap());
        assert_eq!(c.visible_y, y(4.0));
        // A view someone has zoomed stays put.
        c.zoom_in(x(50.0).unwrap());
        let zoomed = c.visible_x(x(50.0).unwrap());
        c.sync(vec![1, 2], x(80.0), y(4.0));
        assert_eq!(c.visible_x(x(80.0).unwrap()), zoomed);
    }

    #[test]
    fn domains() {
        let s = series(vec![1.0, 3.0, 2.0], None);
        assert_eq!(
            full_x_domain(std::slice::from_ref(&s)),
            Some(Domain { min: 0.0, max: 2.0 })
        );
        let y = full_y_domain(&[s]).unwrap();
        assert!((y.min - 0.9).abs() < 1e-12 && (y.max - 3.1).abs() < 1e-12);
        let flat = full_y_domain(&[series(vec![5.0, 5.0], None)]).unwrap();
        assert!(flat.min < 5.0 && flat.max > 5.0);
    }

    #[test]
    fn zoom_is_clamped() {
        let x = Domain {
            min: 0.0,
            max: 100.0,
        };
        let y = Domain {
            min: -1.0,
            max: 1.0,
        };
        let mut c = ChartState::default();
        c.sync(vec![1], Some(x), Some(y));
        for _ in 0..20 {
            c.zoom_in(x);
        }
        assert_eq!(c.visible_x_length, Some(1.0), "zoom in stops at 1%");
        assert!((c.scroll_x - 49.5).abs() < 1e-9, "around the centre");
        for _ in 0..20 {
            c.zoom_out(x);
        }
        assert_eq!(c.visible_x(x), x);
        c.zoom_at(1000.0, (0.5, 0.5), x, y, ZoomMode::XAndY);
        assert!(c.visible_x_length.unwrap() >= 100.0 * MIN_ZOOM);
        // Scrolling never leaves the data.
        c.scroll_by(1e9, x);
        assert!((c.visible_x(x).max - 100.0).abs() < 1e-9);
        c.scroll_by(-1e9, x);
        assert!((c.visible_x(x).min - 0.0).abs() < 1e-9);
    }

    fn plotted_state() -> (ChartState, Domain, Domain) {
        let x = Domain {
            min: 0.0,
            max: 100.0,
        };
        let y = Domain {
            min: -10.0,
            max: 10.0,
        };
        let mut c = ChartState::default();
        c.sync(vec![1], Some(x), Some(y));
        // A 200 x 100 px plot at the origin.
        c.plot_bounds.set(Some(Bounds::new(
            point(px(0.), px(0.)),
            size(px(200.), px(100.)),
        )));
        (c, x, y)
    }

    #[test]
    fn zoom_keeps_the_anchor_point_in_place() {
        let (mut c, x, y) = plotted_state();
        // Zoom in 2x at a quarter of the way across and three quarters down:
        // data x = 25, y = -5 must stay at that spot.
        c.zoom_at(2.0, (0.25, 0.75), x, y, ZoomMode::XAndY);
        let (vx, vy) = (c.visible_x(x), c.visible_y_range(y));
        assert!((vx.length() - 50.0).abs() < 1e-9 && (vy.length() - 10.0).abs() < 1e-9);
        assert!((vx.min + 0.25 * vx.length() - 25.0).abs() < 1e-9);
        assert!((vy.max - 0.75 * vy.length() - -5.0).abs() < 1e-9);
        // Zooming back out returns to the full extent.
        c.zoom_at(0.5, (0.25, 0.75), x, y, ZoomMode::XAndY);
        assert_eq!((c.visible_x(x), c.visible_y_range(y)), (x, y));
        // X-only mode leaves y alone.
        c.zoom_at(4.0, (0.5, 0.5), x, y, ZoomMode::XAxisOnly);
        assert_eq!((c.visible_x(x).length(), c.visible_y_range(y)), (25.0, y));
    }

    #[test]
    fn pan_follows_the_pointer_and_stays_inside_the_data() {
        // Pointer positions are f32 pixels, so compare to about 1e-6 of the range.
        let (mut c, x, y) = plotted_state();
        c.zoom_at(4.0, (0.5, 0.5), x, y, ZoomMode::XAndY); // x 37.5..62.5, y -2.5..2.5
        c.begin_pan(point(px(100.), px(50.)));
        // Dragging 40 px left (a fifth of the plot) moves 5 units later in x;
        // dragging 20 px down (a fifth) shows values 1 unit higher.
        c.pan_to(point(px(60.), px(70.)), x, y);
        assert!((c.visible_x(x).min - 42.5).abs() < 1e-5);
        assert!((c.visible_y_range(y).min - -1.5).abs() < 1e-5);
        // Measured from where the drag began, not accumulated per move.
        c.pan_to(point(px(100.), px(50.)), x, y);
        assert!((c.visible_x(x).min - 37.5).abs() < 1e-5);
        // A huge drag stops at the edge of the data.
        c.pan_to(point(px(-1e6), px(1e6)), x, y);
        assert!((c.visible_x(x).max - 100.0).abs() < 1e-5);
        assert!((c.visible_y_range(y).max - 10.0).abs() < 1e-5);
        c.pan_start = None;
        c.scroll_by(-0.5, x);
        assert!(
            (c.visible_x(x).min - 62.5).abs() < 1e-5,
            "scroll moves half a window"
        );
    }

    #[test]
    fn undo_and_redo_step_through_zooms_and_pans() {
        let (mut c, x, y) = plotted_state();
        let full = c.viewport();
        assert!(!c.can_undo());

        let before = c.viewport();
        c.zoom_at(2.0, (0.5, 0.5), x, y, ZoomMode::XAndY);
        c.record_undo(before);
        let zoomed = c.viewport();

        c.begin_pan(point(px(100.), px(50.)));
        c.pan_to(point(px(60.), px(70.)), x, y);
        let pan = c.pan_start.take().unwrap();
        c.record_undo(pan.viewport);
        let panned = c.viewport();
        assert_ne!(zoomed, panned);

        assert!(c.undo(x, Some(y)));
        assert_eq!(c.viewport(), zoomed);
        assert!(c.undo(x, Some(y)));
        assert_eq!(c.viewport(), full);
        assert!(!c.undo(x, Some(y)), "nothing left to undo");

        assert!(c.redo(x, Some(y)));
        assert_eq!(c.viewport(), zoomed);
        // A new change drops what Redo could have restored.
        let before = c.viewport();
        c.scroll_by(0.25, x);
        c.record_undo(before);
        assert!(!c.redo(x, Some(y)));
    }

    #[test]
    fn unchanged_views_and_scroll_bursts_make_one_step() {
        let (mut c, x, y) = plotted_state();
        // A click that changed nothing records nothing.
        let before = c.viewport();
        c.record_undo(before);
        assert!(!c.can_undo());

        let start = Instant::now();
        let full = c.viewport();
        for i in 0..5 {
            let before = c.viewport();
            c.zoom_at(1.15, (0.5, 0.5), x, y, ZoomMode::XAndY);
            c.record_scroll_undo(before, start + Duration::from_millis(100 * i));
        }
        let burst = c.viewport();
        // A pause starts a new step.
        let before = c.viewport();
        c.zoom_at(1.15, (0.5, 0.5), x, y, ZoomMode::XAndY);
        c.record_scroll_undo(before, start + Duration::from_secs(2));

        assert!(c.undo(x, Some(y)));
        assert_eq!(c.viewport(), burst);
        assert!(c.undo(x, Some(y)));
        assert_eq!(c.viewport(), full, "the whole burst undoes at once");
        assert!(!c.can_undo());
    }

    #[test]
    fn plotting_other_channels_clears_the_history() {
        let (mut c, x, y) = plotted_state();
        let before = c.viewport();
        c.zoom_at(2.0, (0.5, 0.5), x, y, ZoomMode::XAndY);
        c.record_undo(before);
        assert!(c.can_undo());
        c.sync(vec![2], Some(x), Some(y));
        assert!(!c.can_undo());
    }

    #[test]
    fn undo_keeps_the_view_inside_data_that_shrank() {
        let (mut c, x, y) = plotted_state();
        // Zoom in on the end of the data, then undo after a re-read that holds
        // only the first half: the full view comes back, trimmed to what exists.
        let before = c.viewport();
        c.zoom_at(4.0, (1.0, 0.5), x, y, ZoomMode::XAxisOnly);
        c.record_undo(before);
        assert_eq!(c.visible_x(x).min, 75.0);
        let smaller = Domain {
            min: 0.0,
            max: 50.0,
        };
        assert!(c.undo(smaller, Some(y)));
        assert_eq!(c.visible_x(smaller), smaller);
    }

    #[test]
    fn fraction_is_clamped_to_the_plot() {
        let (c, _, _) = plotted_state();
        assert_eq!(c.fraction_at(point(px(50.), px(25.))), Some((0.25, 0.25)));
        assert_eq!(c.fraction_at(point(px(-10.), px(500.))), Some((0.0, 1.0)));
    }

    #[test]
    fn identity_change_resets_viewport() {
        let x = Domain {
            min: 0.0,
            max: 10.0,
        };
        let mut c = ChartState::default();
        c.sync(vec![1], Some(x), None);
        c.zoom_in(x);
        c.cursor_x = Some(3.0);
        c.sync(vec![1], Some(x), None);
        assert_eq!(c.visible_x_length, Some(5.0));
        c.sync(vec![1, 2], Some(x), None);
        assert_eq!((c.visible_x_length, c.cursor_x), (Some(10.0), None));
    }

    #[test]
    fn interpolates_cursor_values() {
        let s = series(vec![0.0, 10.0, 20.0], Some(vec![0.0, 0.5, 1.0]));
        assert_eq!(s.y_at(0.25), Some(5.0));
        assert_eq!(s.y_at(1.0), Some(20.0));
        assert_eq!(s.y_at(1.5), None);
    }

    #[test]
    fn decimation_keeps_extremes() {
        let mut values = vec![0.0; 100_000];
        values[54_321] = 9.0;
        values[77_777] = -4.0;
        let s = series(values, None);
        let pts = decimate(
            &s,
            Domain {
                min: 0.0,
                max: 99_999.0,
            },
            500,
        );
        assert!(pts.len() <= 500 * 4 + 2);
        assert!(pts.iter().any(|p| p.1 == 9.0) && pts.iter().any(|p| p.1 == -4.0));
        assert!(pts.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn ticks_are_round() {
        let labels: Vec<String> = nice_ticks(0.0, 1.0, 5)
            .into_iter()
            .map(|t| t.label)
            .collect();
        assert_eq!(labels, ["0.0", "0.2", "0.4", "0.6", "0.8", "1.0"]);
        let labels: Vec<String> = nice_ticks(-3.0, 12.0, 4)
            .into_iter()
            .map(|t| t.label)
            .collect();
        assert_eq!(labels, ["0", "5", "10"]);
    }
}
