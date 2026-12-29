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

/// Minimum window width in logical pixels.
pub const WINDOW_MIN_WIDTH: f32 = 960.0;

/// Minimum window height in logical pixels.
pub const WINDOW_MIN_HEIGHT: f32 = 640.0;

/// Visual theme constants shared across all Birdproc views.
#[derive(Debug, Clone, Copy)]
pub struct Theme;

impl Theme {
    /// Width of the left navigation rail.
    pub const RAIL_WIDTH: Pixels = px(200.0);
    /// Width of the right queue panel.
    pub const QUEUE_WIDTH: Pixels = px(310.0);
    /// Standard outer padding for panels.
    pub const PANEL_PADDING: Pixels = px(16.0);
    /// Compact spacing between related controls.
    pub const GAP_SM: Pixels = px(8.0);
    /// Medium spacing between sections.
    pub const GAP_MD: Pixels = px(14.0);
    /// Corner radius for cards and buttons.
    pub const RADIUS_MD: Pixels = px(8.0);
    /// Small corner radius for chips/badges.
    pub const RADIUS_SM: Pixels = px(6.0);
    /// Hairline border width.
    pub const BORDER_WIDTH: Pixels = px(1.0);

    /// Primary window background color.
    pub const BG_CANVAS: Rgba = hex_rgba(0x0011_1418);
    /// Side rail and queue panel surface color.
    pub const BG_SURFACE: Rgba = hex_rgba(0x0017_1b20);
    /// Elevated card surface color.
    pub const BG_CARD: Rgba = hex_rgba(0x001f_252c);
    /// Subtle input/field background color.
    pub const BG_INPUT: Rgba = hex_rgba(0x0014_191f);
    /// Subtle hairline border color.
    pub const BORDER_SUBTLE: Rgba = hex_rgba(0x002d_3640);
    /// Primary text color.
    pub const TEXT_PRIMARY: Rgba = hex_rgba(0x00e6_edf3);
    /// Secondary muted text color.
    pub const TEXT_MUTED: Rgba = hex_rgba(0x0091_9eab);
    /// Active accent color.
    pub const ACCENT: Rgba = hex_rgba(0x003b_82f6);
    /// Active tab / primary button background color.
    pub const ACCENT_BG: Rgba = hex_rgba(0x001d_3557);
    /// Success text color.
    pub const SUCCESS: Rgba = hex_rgba(0x004a_de80);
    /// Success subtle background color.
    pub const SUCCESS_BG: Rgba = hex_rgba(0x0014_291d);
    /// Warning border color.
    pub const WARNING_BORDER: Rgba = hex_rgba(0x00d9_7706);
    /// Warning background color.
    pub const WARNING_BG: Rgba = hex_rgba(0x002a_1f0d);
    /// Warning text color.
    pub const WARNING_TEXT: Rgba = hex_rgba(0x00fb_bf24);
    /// Error text/border color.
    pub const ERROR: Rgba = hex_rgba(0x00f8_7171);
    /// Error subtle background color.
    pub const ERROR_BG: Rgba = hex_rgba(0x002d_1618);
}
