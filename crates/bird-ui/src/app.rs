//! Root application state and GPUI `Render` implementation.

use std::path::PathBuf;

use bird_core::{Mode, OutputFormat, TiffCompression, UpscaleModel};
use gpui::{Context, IntoElement, Render, Window};

use crate::form::FormStatus;
use crate::form::finish_form::FinishForm;
use crate::form::prepare_form::PrepareForm;
use crate::jobs::{JobEvent, JobService};
use crate::queue::{JobId, QueueModel};
use crate::views::finish::apply_mode_selection;
use crate::views::provenance::{ProvenanceSummary, load_provenance};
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
    prepare_form: PrepareForm,
    prepare_status: FormStatus,
    queue: QueueModel,
    job_service: Option<JobService>,
    missing_models_count: usize,
    provenance_summary: Option<ProvenanceSummary>,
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
        let prepare_form = PrepareForm::default();
        let prepare_status = prepare_form.form_status();
        Self {
            mode: ActiveMode::Finish,
            finish_form,
            finish_status,
            prepare_form,
            prepare_status,
            queue: QueueModel::new(),
            job_service: None,
            missing_models_count: 0,
            provenance_summary: None,
            advanced_open: false,
            submit_in_flight: false,
            has_finish_result: false,
        }
    }

    /// Attach a [`JobService`] and subscribe to its wakeable `event_rx` via
    /// `cx.spawn` (`recv().await`, no busy polling).
    #[allow(dead_code)]
    pub fn attach_job_service(
        &mut self,
        service: JobService,
        event_rx: async_channel::Receiver<JobEvent>,
        cx: &Context<'_, Self>,
    ) {
        self.job_service = Some(service);
        cx.spawn(async move |this, cx| {
            while let Ok(event) = event_rx.recv().await {
                let updated = this.update(cx, |app, cx| {
                    if app.queue.apply(event) {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Cancel an active or queued job by [`JobId`].
    pub fn cancel_job(&self, id: JobId) {
        if let Some(ref service) = self.job_service {
            service.cancel(id);
        }
    }

    /// Remove all terminal items from the queue.
    pub fn remove_finished_jobs(&mut self) {
        self.queue.remove_finished();
    }

    /// Current queue model.
    pub const fn queue(&self) -> &QueueModel {
        &self.queue
    }

    /// Current Prepare form state.
    pub const fn prepare_form(&self) -> &PrepareForm {
        &self.prepare_form
    }

    /// Cached Prepare form validation status.
    pub const fn prepare_status(&self) -> &FormStatus {
        &self.prepare_status
    }

    /// Number of required models reported missing or mismatched.
    pub const fn missing_models_count(&self) -> usize {
        self.missing_models_count
    }

    /// Currently loaded provenance summary, if any.
    pub const fn provenance_summary(&self) -> Option<&ProvenanceSummary> {
        self.provenance_summary.as_ref()
    }

    /// Clear the provenance drawer.
    pub fn clear_provenance(&mut self) {
        self.provenance_summary = None;
    }

    /// Load a sidecar off the UI thread and populate the provenance drawer.
    pub fn request_provenance(path: PathBuf, cx: &Context<'_, Self>) {
        let (tx, rx) = async_channel::bounded(1);
        drop(std::thread::spawn(move || {
            let result = load_provenance(&path);
            drop(tx.send_blocking(result));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(summary)) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    app.provenance_summary = Some(summary);
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Toggle the `overwrite` opt-in checkbox on the Prepare form.
    pub fn toggle_prepare_overwrite(&mut self) {
        self.prepare_form.overwrite = !self.prepare_form.overwrite;
        self.prepare_status = self.prepare_form.form_status();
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
