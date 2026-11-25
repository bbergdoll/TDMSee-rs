//! TDMSee desktop app: a viewer for National Instruments TDMS files, built with
//! GPUI. Pass a file path to open it on launch.

// Release builds on Windows are GUI programs: no console window behind them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod chart;
mod detail;
mod graph;
mod icons;
mod inspector;
mod render;
mod scrollbar;
mod settings;
mod sidebar;
mod state;
mod text_input;
mod theme;
mod ui;
mod ui_tooltip;
mod window_frame;

use std::path::PathBuf;

use futures::StreamExt;
use gpui::{
    px, size, App, AppContext, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds,
    WindowOptions,
};

use app::*;
use theme::Theme;

fn main() {
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    // Files opened from Finder ("Open With", double-click) arrive as URLs rather
    // than arguments; forward them to the window once it exists.
    let (open_tx, mut open_rx) = futures::channel::mpsc::unbounded::<PathBuf>();
    let app = Application::new();
    app.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|url| file_url_to_path(url)) {
            let _ = open_tx.unbounded_send(path);
        }
    });

    app.run(move |cx: &mut App| {
        text_input::bind_keys(cx);
        cx.bind_keys([
            KeyBinding::new("secondary-o", Open, None),
            KeyBinding::new("secondary-shift-e", ExportCsv, None),
            KeyBinding::new("secondary-enter", ApplyWindow, None),
            KeyBinding::new("secondary-[", PreviousWindow, None),
            KeyBinding::new("secondary-]", NextWindow, None),
            KeyBinding::new("secondary-=", ZoomIn, None),
            KeyBinding::new("secondary--", ZoomOut, None),
            KeyBinding::new("secondary-0", ResetZoom, None),
            KeyBinding::new("secondary-z", UndoZoom, None),
            KeyBinding::new("secondary-shift-z", RedoZoom, None),
            KeyBinding::new("alt-secondary-i", ToggleInspector, None),
            KeyBinding::new("secondary-t", AddTab, None),
            KeyBinding::new("secondary-q", Quit, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        // Closing the window ends the app, except on macOS, where apps stay open.
        #[cfg(not(target_os = "macos"))]
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.set_global(Theme::light());
        update_menus(&settings::Settings::load(), cx);

        let bounds = Bounds::centered(None, size(px(1280.), px(900.)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TDMSee".into()),
                        ..Default::default()
                    }),
                    app_id: Some("TDMSee".into()),
                    // On Linux the app draws its own title bar (see window_frame).
                    // Asking the compositor for one leaves the window frameless on
                    // Wayland desktops that draw none, such as GNOME, and GPUI
                    // cannot tell that apart from a compositor-drawn frame.
                    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                    window_decorations: Some(gpui::WindowDecorations::Client),
                    // A channel table wants room; below this the panes start clipping.
                    window_min_size: Some(size(px(900.), px(600.))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.set_global(Theme::for_appearance(window.appearance()));
                    cx.new(|cx| AppView::new(window, cx))
                },
            )
            .expect("failed to open the TDMSee window");

        window
            .update(cx, |view, window, cx| {
                window.focus(&view.focus_handle);
                if let Some(path) = initial_file.clone() {
                    view.open_file(path, cx);
                }
                cx.activate(true);
            })
            .ok();

        cx.spawn(async move |cx| {
            while let Some(path) = open_rx.next().await {
                window
                    .update(cx, |view, _, cx| view.open_file(path, cx))
                    .ok();
            }
        })
        .detach();
    });
}

/// `file:///Users/me/My%20Log.tdms` → `/Users/me/My Log.tdms`.
fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let text = String::from_utf8(out).ok()?;
    // Windows file URLs look like file:///C:/dir/file.tdms.
    let text = match text.strip_prefix('/') {
        Some(rest) if cfg!(windows) && rest.get(1..2) == Some(":") => rest.to_owned(),
        _ => text,
    };
    Some(PathBuf::from(text))
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_file_urls() {
        let path = super::file_url_to_path("file:///tmp/My%20Log%CE%A9.tdms").unwrap();
        if !cfg!(windows) {
            assert_eq!(path, std::path::PathBuf::from("/tmp/My LogΩ.tdms"));
        }
        assert!(super::file_url_to_path("https://example.com/x.tdms").is_none());
    }
}
