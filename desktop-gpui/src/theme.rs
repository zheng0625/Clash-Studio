//! Semantic design tokens shared by every GPUI page.
//!
//! The palettes mirror `frontend/src/theme.ts` so that the native shell keeps the
//! same contrast contract as the current desktop UI. Values are stored as plain
//! `0xRRGGBB` integers and converted at paint time.

use gpui::{Rgba, rgb};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ClientTheme {
    pub accent: u32,
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub sidebar: u32,
    pub sidebar_text: u32,
    pub secondary: u32,
    pub selected: u32,
    pub border: u32,
    pub success: u32,
    pub warning: u32,
    pub error: u32,
}

pub const LIGHT: ClientTheme = ClientTheme {
    background: 0xF5F7FA,
    sidebar: 0xEBEFF4,
    surface: 0xFFFFFF,
    selected: 0xE7EDF5,
    border: 0xD7DFE9,
    text: 0x182333,
    secondary: 0x586679,
    sidebar_text: 0x182333,
    accent: 0x2563EB,
    success: 0x15803D,
    warning: 0xA16207,
    error: 0xDC2626,
};

pub const DARK: ClientTheme = ClientTheme {
    background: 0x101318,
    sidebar: 0x171B22,
    surface: 0x1C222B,
    selected: 0x262E39,
    border: 0x343D49,
    text: 0xF0F3F8,
    secondary: 0xA2ACBA,
    sidebar_text: 0xF0F3F8,
    accent: 0x60A5FA,
    success: 0x4ADE80,
    warning: 0xF59E0B,
    error: 0xEF4444,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub fn theme(self) -> ClientTheme {
        match self {
            ThemeMode::Light => LIGHT,
            ThemeMode::Dark => DARK,
        }
    }
}

impl ClientTheme {
    pub fn accent(self) -> Rgba {
        rgb(self.accent)
    }
    pub fn background(self) -> Rgba {
        rgb(self.background)
    }
    pub fn surface(self) -> Rgba {
        rgb(self.surface)
    }
    pub fn text(self) -> Rgba {
        rgb(self.text)
    }
    pub fn sidebar(self) -> Rgba {
        rgb(self.sidebar)
    }
    pub fn sidebar_text(self) -> Rgba {
        rgb(self.sidebar_text)
    }
    pub fn secondary(self) -> Rgba {
        rgb(self.secondary)
    }
    pub fn selected(self) -> Rgba {
        rgb(self.selected)
    }
    pub fn border(self) -> Rgba {
        rgb(self.border)
    }
    pub fn success(self) -> Rgba {
        rgb(self.success)
    }
    pub fn warning(self) -> Rgba {
        rgb(self.warning)
    }
    pub fn error(self) -> Rgba {
        rgb(self.error)
    }

    /// Accent-tinted fill used by selected rows and active navigation items.
    pub fn accent_soft(self) -> Rgba {
        let a = self.accent;
        let b = self.surface;
        let mix = |shift: u32| {
            let ca = (a >> shift) & 0xFF;
            let cb = (b >> shift) & 0xFF;
            ((ca as f32 * 0.16) + (cb as f32 * 0.84)) as u32
        };
        rgb((mix(16) << 16) | (mix(8) << 8) | mix(0))
    }
}

/// Layout constants mirroring the current 840x760 window contract.
pub mod metrics {
    pub const WINDOW_WIDTH: f32 = 840.0;
    pub const WINDOW_HEIGHT: f32 = 760.0;
    pub const MIN_WIDTH: f32 = 720.0;
    pub const MIN_HEIGHT: f32 = 520.0;
    pub const TITLEBAR_HEIGHT: f32 = 44.0;
    pub const BOTTOM_NAV_HEIGHT: f32 = 60.0;
    pub const GAP: f32 = 12.0;
    pub const CARD_RADIUS: f32 = 12.0;
}

/// `Rgba` in gpui 0.2 exposes alpha through the field only; keep call sites
/// readable with a small extension trait.
pub trait AlphaColor {
    fn alpha(self, alpha: f32) -> Rgba;
}

impl AlphaColor for Rgba {
    fn alpha(mut self, alpha: f32) -> Rgba {
        self.a = alpha;
        self
    }
}
