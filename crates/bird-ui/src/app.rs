//! Root application state and GPUI `Render` implementation.

use gpui::{Context, IntoElement, Render, Window};

use crate::views::shell::render_shell;

/// Active workflow tab in the left navigation rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveMode {
    /// RAW CR3 → linear DNG denoise workflow.
    Prepare,
    /// 16-bit TIFF / JPEG upscale and detail workflow.
    #[default]
    Finish,
}

impl ActiveMode {
    /// Human-readable tab label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Prepare => "Prepare",
            Self::Finish => "Finish",
        }
    }
}

/// Root GPUI view for Birdproc.
#[derive(Debug, Default)]
pub struct BirdApp {
    mode: ActiveMode,
}

impl BirdApp {
    /// Create a new `BirdApp` with the default workflow mode.
    pub const fn new() -> Self {
        Self {
            mode: ActiveMode::Finish,
        }
    }

    /// Currently active workflow mode.
    pub const fn mode(&self) -> ActiveMode {
        self.mode
    }

    /// Switch the active workflow mode.
    pub const fn set_mode(&mut self, mode: ActiveMode) {
        self.mode = mode;
    }
}

impl Render for BirdApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        render_shell(self, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WINDOW_TITLE;

    #[test]
    fn switching_active_mode_updates_label() {
        let mut app = BirdApp::new();
        assert_eq!(app.mode(), ActiveMode::Finish);
        assert_eq!(app.mode().label(), "Finish");

        app.set_mode(ActiveMode::Prepare);
        assert_eq!(app.mode(), ActiveMode::Prepare);
        assert_eq!(app.mode().label(), "Prepare");
    }

    #[test]
    fn window_title_is_birdproc() {
        assert_eq!(WINDOW_TITLE, "Birdproc");
    }
}
