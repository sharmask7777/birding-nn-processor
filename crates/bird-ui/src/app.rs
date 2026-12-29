//! Root application state and GPUI `Render` implementation.

use bird_core::{Mode, OutputFormat, TiffCompression, UpscaleModel};
use gpui::{Context, IntoElement, Render, Window};

use crate::form::FormStatus;
use crate::form::finish_form::FinishForm;
use crate::views::finish::apply_mode_selection;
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
#[derive(Debug)]
pub struct BirdApp {
    mode: ActiveMode,
    finish_form: FinishForm,
    finish_status: FormStatus,
    advanced_open: bool,
    submit_in_flight: bool,
    has_finish_result: bool,
}

impl Default for BirdApp {
    fn default() -> Self {
        Self::new()
    }
}

impl BirdApp {
    /// Create a new `BirdApp` with the default workflow mode.
    pub fn new() -> Self {
        let finish_form = FinishForm::default();
        let finish_status = finish_form.form_status();
        Self {
            mode: ActiveMode::Finish,
            finish_form,
            finish_status,
            advanced_open: false,
            submit_in_flight: false,
            has_finish_result: false,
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

    /// Current Finish form state.
    pub const fn finish_form(&self) -> &FinishForm {
        &self.finish_form
    }

    /// Cached Finish form validation status.
    pub const fn finish_status(&self) -> &FormStatus {
        &self.finish_status
    }

    /// Whether the collapsible Advanced (crop) section is expanded.
    pub const fn advanced_open(&self) -> bool {
        self.advanced_open
    }

    /// Whether a job submission is currently in flight.
    pub const fn submit_in_flight(&self) -> bool {
        self.submit_in_flight
    }

    /// Whether a Finish output preview has been shown at least once.
    pub const fn has_finish_result(&self) -> bool {
        self.has_finish_result
    }

    /// Switch the Finish mode, auto-pairing its default model while keeping
    /// `allow_generative` unchecked.
    pub fn set_finish_mode(&mut self, mode: Mode) {
        apply_mode_selection(&mut self.finish_form, mode);
        self.recompute_finish_status();
    }

    /// Select an upscale model for the Finish form.
    pub fn set_finish_model(&mut self, model: UpscaleModel) {
        self.finish_form.model = model;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Select the output container format for the Finish form.
    pub fn set_finish_format(&mut self, format: OutputFormat) {
        self.finish_form.format = format;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Select the TIFF compression setting for the Finish form.
    pub fn set_finish_compression(&mut self, compression: TiffCompression) {
        self.finish_form.compression = compression;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Toggle the `allow_generative` opt-in checkbox.
    pub fn toggle_allow_generative(&mut self) {
        self.finish_form.allow_generative = !self.finish_form.allow_generative;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Toggle the `allow_4x` opt-in checkbox.
    pub fn toggle_allow_4x(&mut self) {
        self.finish_form.allow_4x = !self.finish_form.allow_4x;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Toggle the `overwrite` opt-in checkbox.
    pub fn toggle_overwrite(&mut self) {
        self.finish_form.overwrite = !self.finish_form.overwrite;
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Toggle the collapsible Advanced (crop) section.
    pub const fn toggle_advanced(&mut self) {
        self.advanced_open = !self.advanced_open;
    }

    fn recompute_finish_status(&mut self) {
        self.finish_status = self.finish_form.form_status();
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
