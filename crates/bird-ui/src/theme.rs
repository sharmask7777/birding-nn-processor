//! Design tokens and layout constants for the Birdproc GPUI desktop app.

use gpui::{Pixels, Rgba, px};

#[allow(clippy::cast_precision_loss)]
const fn hex_rgba(hex: u32) -> Rgba {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Rgba { r, g, b, a: 1.0 }
}

/// Window title displayed in the native title bar.
pub const WINDOW_TITLE: &str = "Birdproc";

/// Default window width in logical pixels.
pub const WINDOW_WIDTH: f32 = 1280.0;

/// Default window height in logical pixels.
pub const WINDOW_HEIGHT: f32 = 820.0;

/// Visual theme constants shared across all Birdproc views.
#[derive(Debug, Clone, Copy)]
pub struct Theme;

impl Theme {
    /// Width of the left navigation rail.
    pub const RAIL_WIDTH: Pixels = px(180.0);
    /// Width of the right queue panel.
    pub const QUEUE_WIDTH: Pixels = px(300.0);
    /// Standard outer padding for panels.
    pub const PANEL_PADDING: Pixels = px(16.0);
    /// Compact spacing between related controls.
    pub const GAP_SM: Pixels = px(8.0);
    /// Medium spacing between sections.
    #[allow(dead_code)]
    pub const GAP_MD: Pixels = px(16.0);
    /// Corner radius for cards and buttons.
    pub const RADIUS_MD: Pixels = px(8.0);
    /// Hairline border width.
    pub const BORDER_WIDTH: Pixels = px(1.0);

    /// Primary window background color.
    pub const BG_CANVAS: Rgba = hex_rgba(0x0014_171a);
    /// Side rail and queue panel surface color.
    pub const BG_SURFACE: Rgba = hex_rgba(0x001b_2025);
    /// Elevated card surface color.
    pub const BG_CARD: Rgba = hex_rgba(0x0022_282f);
    /// Subtle hairline border color.
    pub const BORDER_SUBTLE: Rgba = hex_rgba(0x002f_3740);
    /// Primary text color.
    pub const TEXT_PRIMARY: Rgba = hex_rgba(0x00e6_edf3);
    /// Secondary muted text color.
    pub const TEXT_MUTED: Rgba = hex_rgba(0x008b_98a5);
    /// Active accent color.
    pub const ACCENT: Rgba = hex_rgba(0x003b_82f6);
    /// Active tab background color.
    pub const ACCENT_BG: Rgba = hex_rgba(0x001f_3554);
}
