//! Small vector icons, drawn as paths so they look the same on every platform
//! regardless of which symbol glyphs the system fonts carry.

use gpui::{canvas, point, prelude::*, px, Bounds, Hsla, PathBuilder, Pixels, Point};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    ChevronRight,
    ChevronDown,
    ChevronLeft,
    ChevronUpDown,
    Circle,
    CircleCheck,
    JumpStart,
    JumpEnd,
    Plus,
    Close,
    /// A filled circle with a cross: clears a field.
    Clear,
    Search,
    Folder,
    Export,
    Sidebar,
    ZoomIn,
    ZoomOut,
    Cursor,
    Move,
    Undo,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
}

pub fn icon(kind: Icon, color: Hsla, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(kind, color, bounds, window),
    )
    .w(px(size))
    .h(px(size))
    .flex_none()
}

fn paint(kind: Icon, color: Hsla, b: Bounds<Pixels>, window: &mut gpui::Window) {
    let s = f32::from(b.size.width.min(b.size.height));
    let o = b.origin;
    // Points in a 0..1 unit square.
    let p = |x: f32, y: f32| -> Point<Pixels> { point(o.x + px(x * s), o.y + px(y * s)) };
    let w = px((s / 10.).max(1.2));

    let stroke = |window: &mut gpui::Window, pts: &[(f32, f32)], close: bool| {
        let mut builder = PathBuilder::stroke(w);
        builder.move_to(p(pts[0].0, pts[0].1));
        for &(x, y) in &pts[1..] {
            builder.line_to(p(x, y));
        }
        if close {
            builder.close();
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };
    let circle = |window: &mut gpui::Window, cx: f32, cy: f32, r: f32, fill: bool| {
        let mut builder = if fill {
            PathBuilder::fill()
        } else {
            PathBuilder::stroke(w)
        };
        let start = p(cx + r, cy);
        builder.move_to(start);
        builder.arc_to(
            point(px(r * s), px(r * s)),
            px(0.),
            false,
            false,
            p(cx - r, cy),
        );
        builder.arc_to(point(px(r * s), px(r * s)), px(0.), false, false, start);
        builder.close();
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };
    let triangle = |window: &mut gpui::Window, pts: [(f32, f32); 3]| {
        let mut builder = PathBuilder::fill();
        builder.move_to(p(pts[0].0, pts[0].1));
        builder.line_to(p(pts[1].0, pts[1].1));
        builder.line_to(p(pts[2].0, pts[2].1));
        builder.close();
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };

    match kind {
        Icon::ChevronRight => stroke(window, &[(0.35, 0.2), (0.65, 0.5), (0.35, 0.8)], false),
        Icon::ChevronLeft => stroke(window, &[(0.65, 0.2), (0.35, 0.5), (0.65, 0.8)], false),
        Icon::ChevronDown => stroke(window, &[(0.2, 0.35), (0.5, 0.65), (0.8, 0.35)], false),
        Icon::ChevronUpDown => {
            stroke(window, &[(0.3, 0.4), (0.5, 0.2), (0.7, 0.4)], false);
            stroke(window, &[(0.3, 0.6), (0.5, 0.8), (0.7, 0.6)], false);
        }
        Icon::Circle => circle(window, 0.5, 0.5, 0.4, false),
        Icon::CircleCheck => {
            circle(window, 0.5, 0.5, 0.45, true);
            let mut builder = PathBuilder::stroke(w * 1.3);
            builder.move_to(p(0.28, 0.52));
            builder.line_to(p(0.44, 0.67));
            builder.line_to(p(0.72, 0.35));
            if let Ok(path) = builder.build() {
                window.paint_path(path, gpui::white());
            }
        }
        Icon::JumpStart => {
            stroke(window, &[(0.2, 0.2), (0.2, 0.8)], false);
            triangle(window, [(0.8, 0.2), (0.8, 0.8), (0.3, 0.5)]);
        }
        Icon::JumpEnd => {
            stroke(window, &[(0.8, 0.2), (0.8, 0.8)], false);
            triangle(window, [(0.2, 0.2), (0.2, 0.8), (0.7, 0.5)]);
        }
        Icon::Plus => {
            stroke(window, &[(0.5, 0.2), (0.5, 0.8)], false);
            stroke(window, &[(0.2, 0.5), (0.8, 0.5)], false);
        }
        Icon::Close => {
            stroke(window, &[(0.25, 0.25), (0.75, 0.75)], false);
            stroke(window, &[(0.75, 0.25), (0.25, 0.75)], false);
        }
        Icon::Clear => {
            circle(window, 0.5, 0.5, 0.45, true);
            for (from, to) in [((0.34, 0.34), (0.66, 0.66)), ((0.66, 0.34), (0.34, 0.66))] {
                let mut builder = PathBuilder::stroke(w);
                builder.move_to(p(from.0, from.1));
                builder.line_to(p(to.0, to.1));
                if let Ok(path) = builder.build() {
                    window.paint_path(path, gpui::white());
                }
            }
        }
        Icon::Search => {
            circle(window, 0.42, 0.42, 0.28, false);
            stroke(window, &[(0.62, 0.62), (0.88, 0.88)], false);
        }
        Icon::WindowMinimize => stroke(window, &[(0.25, 0.55), (0.75, 0.55)], false),
        Icon::WindowMaximize => stroke(
            window,
            &[(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)],
            true,
        ),
        Icon::WindowRestore => {
            stroke(
                window,
                &[(0.22, 0.38), (0.62, 0.38), (0.62, 0.78), (0.22, 0.78)],
                true,
            );
            stroke(
                window,
                &[
                    (0.38, 0.38),
                    (0.38, 0.22),
                    (0.78, 0.22),
                    (0.78, 0.62),
                    (0.62, 0.62),
                ],
                false,
            );
        }
        Icon::Folder => stroke(
            window,
            &[
                (0.1, 0.25),
                (0.4, 0.25),
                (0.48, 0.35),
                (0.9, 0.35),
                (0.9, 0.8),
                (0.1, 0.8),
            ],
            true,
        ),
        Icon::Export => {
            stroke(
                window,
                &[
                    (0.35, 0.4),
                    (0.15, 0.4),
                    (0.15, 0.9),
                    (0.85, 0.9),
                    (0.85, 0.4),
                    (0.65, 0.4),
                ],
                false,
            );
            stroke(window, &[(0.5, 0.6), (0.5, 0.08)], false);
            stroke(window, &[(0.32, 0.25), (0.5, 0.08), (0.68, 0.25)], false);
        }
        Icon::Sidebar => {
            stroke(
                window,
                &[(0.1, 0.2), (0.9, 0.2), (0.9, 0.8), (0.1, 0.8)],
                true,
            );
            stroke(window, &[(0.62, 0.2), (0.62, 0.8)], false);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            circle(window, 0.42, 0.42, 0.28, false);
            stroke(window, &[(0.62, 0.62), (0.88, 0.88)], false);
            stroke(window, &[(0.3, 0.42), (0.54, 0.42)], false);
            if kind == Icon::ZoomIn {
                stroke(window, &[(0.42, 0.3), (0.42, 0.54)], false);
            }
        }
        Icon::Cursor => {
            stroke(window, &[(0.5, 0.1), (0.5, 0.9)], false);
            stroke(window, &[(0.3, 0.1), (0.7, 0.1)], false);
            stroke(window, &[(0.3, 0.9), (0.7, 0.9)], false);
        }
        Icon::Undo => {
            // An arrow curving back to the left.
            stroke(
                window,
                &[
                    (0.82, 0.84),
                    (0.82, 0.58),
                    (0.74, 0.42),
                    (0.58, 0.34),
                    (0.18, 0.34),
                ],
                false,
            );
            stroke(window, &[(0.36, 0.16), (0.18, 0.34), (0.36, 0.52)], false);
        }
        Icon::Move => {
            // Four-way arrows: the pan tool.
            stroke(window, &[(0.5, 0.08), (0.5, 0.92)], false);
            stroke(window, &[(0.08, 0.5), (0.92, 0.5)], false);
            stroke(window, &[(0.36, 0.22), (0.5, 0.08), (0.64, 0.22)], false);
            stroke(window, &[(0.36, 0.78), (0.5, 0.92), (0.64, 0.78)], false);
            stroke(window, &[(0.22, 0.36), (0.08, 0.5), (0.22, 0.64)], false);
            stroke(window, &[(0.78, 0.36), (0.92, 0.5), (0.78, 0.64)], false);
        }
    }
}

#[cfg(test)]
mod tests {
    /// Renders the macOS disk image background, assets/dmg/background.svg, to
    /// background.png and background@2x.png beside it, which scripts/macos-dmg.sh
    /// uses. Run it after changing the SVG:
    /// `cargo test -p tdmsee-gui dmg_background -- --ignored`.
    #[test]
    #[ignore]
    fn dmg_background() {
        use resvg::{tiny_skia, usvg};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dmg");
        let svg = std::fs::read(dir.join("background.svg")).unwrap();
        let mut options = usvg::Options::default();
        options.fontdb_mut().load_system_fonts();
        let tree = usvg::Tree::from_data(&svg, &options).unwrap();
        let size = tree.size().to_int_size();
        for (scale, name) in [(1, "background.png"), (2, "background@2x.png")] {
            let mut pixmap =
                tiny_skia::Pixmap::new(size.width() * scale, size.height() * scale).unwrap();
            let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
            resvg::render(&tree, transform, &mut pixmap.as_mut());
            pixmap.save_png(dir.join(name)).unwrap();
        }
    }
}
