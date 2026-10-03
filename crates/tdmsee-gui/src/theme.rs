//! Colours for light and dark appearance, and the series palette.

use gpui::{rgb, rgba, Global, Hsla, WindowAppearance};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub background: Hsla,
    pub panel: Hsla,
    pub toolbar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub hover: Hsla,
    pub row_alt: Hsla,
    pub input: Hsla,
    pub control: Hsla,
    pub grid: Hsla,
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

fn ca(v: u32) -> Hsla {
    rgba(v).into()
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            background: c(0xffffff),
            panel: c(0xf5f5f7),
            toolbar: c(0xececee),
            border: c(0xd2d2d7),
            text: c(0x1d1d1f),
            muted: c(0x6e6e73),
            accent: c(0x007aff),
            accent_soft: ca(0x007aff33),
            hover: ca(0x0000000f),
            row_alt: ca(0x00000008),
            input: c(0xffffff),
            control: c(0xe3e3e8),
            grid: ca(0x0000001a),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            background: c(0x1e1e1e),
            panel: c(0x252527),
            toolbar: c(0x2c2c2e),
            border: c(0x3a3a3c),
            text: c(0xf5f5f7),
            muted: c(0xa1a1a6),
            accent: c(0x0a84ff),
            accent_soft: ca(0x0a84ff44),
            hover: ca(0xffffff14),
            row_alt: ca(0xffffff08),
            input: c(0x1c1c1e),
            control: c(0x3a3a3c),
            grid: ca(0xffffff1f),
        }
    }

    /// Series colours, matching the Swift app's palette: red, blue, green,
    /// orange, pink, teal, indigo, brown, mint, cyan (Apple system colours).
    pub fn series(&self, index: usize) -> Hsla {
        const LIGHT: [u32; 10] = [
            0xff3b30, 0x007aff, 0x34c759, 0xff9500, 0xff2d55, 0x30b0c7, 0x5856d6, 0xa2845e,
            0x00c7be, 0x32ade6,
        ];
        const DARK: [u32; 10] = [
            0xff453a, 0x0a84ff, 0x30d158, 0xff9f0a, 0xff375f, 0x40c8e0, 0x5e5ce6, 0xac8e68,
            0x63e6e2, 0x64d2ff,
        ];
        let table = if self.dark { DARK } else { LIGHT };
        c(table[index % table.len()])
    }
}

pub fn with_alpha(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: alpha, ..color }
}

impl Global for Theme {}
