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

use futures::channel::mpsc::UnboundedSender;
use futures::StreamExt;
use gpui::{
    px, size, App, AppContext, AsyncApp, Bounds, Task, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions,
};

use app::*;
use theme::Theme;

/// Something to show in the window, which is opened again first if it was closed.
enum Request {
    /// Just the window, as when the Dock icon is clicked.
    Show,
    File(PathBuf),
    /// An entry of the Open Recent menu.
    Recent(usize),
}

fn main() {
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    // Files opened from Finder ("Open With", double-click) arrive as URLs rather
    // than arguments; forward them to the window once it exists.
    let (request_tx, mut request_rx) = futures::channel::mpsc::unbounded::<Request>();
    let app = gpui_platform::application();
    app.on_open_urls({
        let requests = request_tx.clone();
        move |urls| {
            for path in urls.iter().filter_map(|url| file_url_to_path(url)) {
                let _ = requests.unbounded_send(Request::File(path));
            }
        }
    });
    app.on_reopen({
        let requests = request_tx.clone();
        move |_| {
            let _ = requests.unbounded_send(Request::Show);
        }
    });

    app.run(move |cx: &mut App| {
        text_input::bind_keys(cx);
        cx.bind_keys([
            ui::key_binding("secondary-o", Open, None, cx),
            ui::key_binding("secondary-shift-e", ExportCsv, None, cx),
            ui::key_binding("secondary-enter", ApplyWindow, None, cx),
            ui::key_binding("secondary-[", PreviousWindow, None, cx),
            ui::key_binding("secondary-]", NextWindow, None, cx),
            ui::key_binding("secondary-=", ZoomIn, None, cx),
            ui::key_binding("secondary--", ZoomOut, None, cx),
            ui::key_binding("secondary-0", ResetZoom, None, cx),
            ui::key_binding("secondary-z", UndoZoom, None, cx),
            ui::key_binding("secondary-shift-z", RedoZoom, None, cx),
            ui::key_binding("alt-secondary-i", ToggleInspector, None, cx),
            ui::key_binding("secondary-t", AddTab, None, cx),
            ui::key_binding("secondary-q", Quit, None, cx),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        handle_open_without_window(request_tx, cx);
        // Closing the window ends the app, except on macOS, where apps stay open.
        #[cfg(not(target_os = "macos"))]
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.set_global(Theme::light());
        update_menus(&settings::Settings::load(), cx);

        let window = open_main_window(cx);
        cx.spawn(async move |cx| {
            let window = window.await.expect("failed to open the TDMSee window");
            window
                .update(cx, |view, window, cx| {
                    window.focus(&view.focus_handle, cx);
                    if let Some(path) = initial_file {
                        view.open_file(path, cx);
                    }
                    cx.activate(true);
                })
                .ok();

            // One at a time, so that several files opened together share a window.
            while let Some(request) = request_rx.next().await {
                if let Err(error) = handle_request(request, cx).await {
                    eprintln!("failed to open the TDMSee window: {error}");
                }
            }
        })
        .detach();
    });
}

fn open_main_window(cx: &mut App) -> Task<anyhow::Result<WindowHandle<AppView>>> {
    let bounds = Bounds::centered(None, size(px(1280.), px(900.)), cx);
    cx.open_window(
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
}

/// Keeps the File menu's open commands working while no window is active. On macOS
/// the app outlives its window, and a menu item with no handler is disabled. An
/// active window handles these actions itself, before they get here.
fn handle_open_without_window(requests: UnboundedSender<Request>, cx: &mut App) {
    cx.on_action({
        let requests = requests.clone();
        move |_: &Open, cx| {
            let requests = requests.clone();
            let paths = cx.prompt_for_paths(open_prompt_options());
            cx.spawn(async move |_| match paths.await {
                // Cancelling leaves the app as it was, with no window.
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = requests.unbounded_send(Request::File(path));
                    }
                }
                Ok(Err(error)) => eprintln!("failed to show the file picker: {error}"),
                _ => {}
            })
            .detach();
        }
    });
    cx.on_action(move |action: &OpenRecent, _| {
        let _ = requests.unbounded_send(Request::Recent(action.index));
    });
}

/// Brings the window forward, opening it if it was closed, and shows the request in it.
async fn handle_request(request: Request, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let existing = cx.update(|cx| {
        cx.windows()
            .into_iter()
            .find_map(|window| window.downcast::<AppView>())
    });
    let window = match existing {
        Some(window) => window,
        None => cx.update(open_main_window).await?,
    };
    window.update(cx, |view, window, cx| {
        if existing.is_none() {
            window.focus(&view.focus_handle, cx);
        }
        window.activate_window();
        cx.activate(true);
        match request {
            Request::Show => {}
            Request::File(path) => view.open_file(path, cx),
            Request::Recent(index) => view.open_recent(index, cx),
        }
    })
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
