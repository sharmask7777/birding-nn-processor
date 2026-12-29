//! Root application state and GPUI `Render` implementation.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bird_core::{CropRect, Mode, OutputFormat, TiffCompression, UpscaleModel, parse_centipx};
use bird_io::read_finish_dims;
use bird_models::{ExecutionProvider, ModelState};
use bird_workflow::{JobRequest, PrepareOverrides, PrepareRequest, install_models, models_status};
use gpui::{Context, IntoElement, Render, RenderImage, Window};

use crate::form::FormStatus;
use crate::form::finish_form::{
    CropPreset, FinishForm, MaskMode, apply_crop_preset, format_crop_rect, parse_crop_rect_opt,
};
use crate::form::prepare_form::PrepareForm;
use crate::inputs::{
    pick_finish_files, pick_mask_file, pick_output_folder, pick_prepare_files, pick_save_mask_path,
};
use crate::jobs::{JobEvent, JobService};
use crate::mask_gen::{build_mask_preview_image, next_auto_mask_temp_path, write_auto_mask_png};
use crate::preview::{
    DEFAULT_PREVIEW_CACHE_CAP, DEFAULT_PREVIEW_MAX_EDGE, PreviewCache, PreviewState,
    load_preview_state,
};
use crate::queue::{JobId, QueueModel};
use crate::views::finish::{apply_mode_selection, build_finish_requests};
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

/// Preview display mode in the Finish workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewLayout {
    /// Show input and output side by side.
    #[default]
    SideBySide,
    /// Show only the input preview.
    Before,
    /// Show only the output preview.
    After,
}

/// Root GPUI view for Birdproc.
#[allow(clippy::struct_excessive_bools)]
pub struct BirdApp {
    mode: ActiveMode,
    finish_form: FinishForm,
    finish_status: FormStatus,
    prepare_form: PrepareForm,
    prepare_status: FormStatus,
    queue: QueueModel,
    job_service: Option<JobService>,
    installed_models_count: usize,
    total_models_count: usize,
    missing_models_count: usize,
    installing_models: bool,
    provenance_summary: Option<ProvenanceSummary>,
    show_help: bool,
    advanced_open: bool,
    finish_input_dims: Option<(u32, u32)>,
    crop_preset: Option<CropPreset>,
    auto_mask_preview: Option<Arc<RenderImage>>,
    submit_in_flight: bool,
    has_finish_result: bool,
    preview_cache: PreviewCache,
    input_preview_path: Option<PathBuf>,
    output_preview_path: Option<PathBuf>,
    prepare_preview_path: Option<PathBuf>,
    preview_layout: PreviewLayout,
    last_error: Option<String>,
    last_notice: Option<String>,
}

impl Default for BirdApp {
    fn default() -> Self {
        Self::new()
    }
}

fn file_mtime(path: &Path) -> SystemTime {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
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
            installed_models_count: 0,
            total_models_count: 5,
            missing_models_count: 0,
            installing_models: false,
            provenance_summary: None,
            show_help: true,
            advanced_open: true,
            finish_input_dims: None,
            crop_preset: Some(CropPreset::Full),
            auto_mask_preview: None,
            submit_in_flight: false,
            has_finish_result: false,
            preview_cache: PreviewCache::new(DEFAULT_PREVIEW_CACHE_CAP),
            input_preview_path: None,
            output_preview_path: None,
            prepare_preview_path: None,
            preview_layout: PreviewLayout::SideBySide,
            last_error: None,
            last_notice: None,
        }
    }

    /// Attach a [`JobService`] and subscribe to its wakeable `event_rx` via
    /// `cx.spawn` (`recv().await`, no busy polling).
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
                    let finished_outcome = match &event {
                        JobEvent::Finished(_, Ok(outcome)) => Some(outcome.clone()),
                        _ => None,
                    };
                    let failed_msg = match &event {
                        JobEvent::Finished(_, Err(err)) => Some(err.to_string()),
                        _ => None,
                    };
                    let applied = app.queue.apply(event);
                    if let Some(outcome) = finished_outcome {
                        app.submit_in_flight = false;
                        app.last_error = None;
                        app.last_notice = Some(format!(
                            "Saved {}",
                            outcome
                                .output_path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                        ));
                        let out_path = outcome.output_path;
                        match app.mode {
                            ActiveMode::Finish => {
                                app.has_finish_result = true;
                                app.finish_form.mark_result_shown();
                                app.output_preview_path = Some(out_path.clone());
                            }
                            ActiveMode::Prepare => {
                                app.prepare_preview_path = Some(out_path.clone());
                            }
                        }
                        if let Some(preview_src) = outcome.preview_source {
                            app.request_preview(&preview_src, cx);
                        } else {
                            app.request_preview(&out_path, cx);
                        }
                    } else if let Some(msg) = failed_msg {
                        app.submit_in_flight = false;
                        app.last_error = Some(msg);
                    }
                    if applied {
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

    /// Refresh model store installation status off the UI thread.
    pub fn refresh_models_status(cx: &Context<'_, Self>) {
        let (tx, rx) = async_channel::bounded(1);
        drop(std::thread::spawn(move || {
            let result = models_status(None);
            drop(tx.send_blocking(result));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(statuses)) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    app.total_models_count = statuses.len();
                    app.installed_models_count = statuses
                        .iter()
                        .filter(|s| matches!(s.state, ModelState::Installed))
                        .count();
                    app.missing_models_count = app.total_models_count - app.installed_models_count;
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Import pinned models from the default darktable directory off the UI thread.
    pub fn import_models_async(&mut self, cx: &Context<'_, Self>) {
        if self.installing_models {
            return;
        }
        self.installing_models = true;
        self.last_error = None;
        self.last_notice = Some("Importing models from ~/.local/share/darktable/models...".into());
        let (tx, rx) = async_channel::bounded(1);
        drop(std::thread::spawn(move || {
            let Some(home) = std::env::var_os("HOME") else {
                drop(tx.send_blocking(Err("HOME environment variable not set".to_string())));
                return;
            };
            let source = PathBuf::from(home).join(".local/share/darktable/models");
            let result = install_models(&source, None, None)
                .map(|report| {
                    format!(
                        "Imported {} model(s), {} already valid",
                        report.imported.len(),
                        report.already_valid.len()
                    )
                })
                .map_err(|e| e.to_string());
            drop(tx.send_blocking(result));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok(result) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    app.installing_models = false;
                    match result {
                        Ok(msg) => {
                            app.last_notice = Some(msg);
                            Self::refresh_models_status(cx);
                        }
                        Err(err) => {
                            app.last_error = Some(err);
                        }
                    }
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Open native multi-select picker for Finish TIFF/JPEG inputs.
    pub fn choose_finish_inputs(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let files = pick_finish_files().await;
            if files.is_empty() {
                return;
            }
            drop(this.update(cx, |app, cx| {
                let first = files.first().cloned();
                if app.finish_form.output_dir.is_none()
                    && let Some(ref f) = first
                    && let Some(parent) = f.parent()
                {
                    app.finish_form.output_dir = Some(parent.to_path_buf());
                }
                app.finish_form.inputs = files;
                app.finish_form.crop_text.clear();
                app.finish_input_dims = None;
                app.crop_preset = Some(CropPreset::Full);
                app.finish_form.mark_dirty();
                app.rebuild_auto_mask_preview();
                app.recompute_finish_status();
                app.last_error = None;
                if let Some(path) = first {
                    app.input_preview_path = Some(path.clone());
                    app.request_preview(&path, cx);
                    Self::request_finish_input_dims(&path, cx);
                }
                cx.notify();
            }));
        })
        .detach();
    }

    /// Read the selected Finish input's header dimensions off the UI thread.
    fn request_finish_input_dims(path: &Path, cx: &Context<'_, Self>) {
        let (tx, rx) = async_channel::bounded(1);
        let worker_path = path.to_path_buf();
        drop(std::thread::spawn(move || {
            let result = read_finish_dims(&worker_path).map(|d| (d.width(), d.height()));
            drop(tx.send_blocking((worker_path, result)));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok((loaded_path, Ok(dims))) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    if app.finish_form.inputs.first() != Some(&loaded_path) {
                        return;
                    }
                    app.finish_input_dims = Some(dims);
                    if let Some(preset) = app.crop_preset
                        && preset != CropPreset::Full
                    {
                        app.finish_form.crop_text = apply_crop_preset(dims, preset)
                            .map_or_else(String::new, format_crop_rect);
                        app.finish_form.mark_dirty();
                    }
                    app.rebuild_auto_mask_preview();
                    app.recompute_finish_status();
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Open native folder picker for Finish output directory.
    pub fn choose_finish_output_dir(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let Some(dir) = pick_output_folder().await else {
                return;
            };
            drop(this.update(cx, |app, cx| {
                app.finish_form.output = None;
                app.finish_form.output_dir = Some(dir);
                app.finish_form.mark_dirty();
                app.recompute_finish_status();
                cx.notify();
            }));
        })
        .detach();
    }

    /// Open native picker for an optional Finish detail mask.
    pub fn choose_mask_file(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let Some(path) = pick_mask_file().await else {
                return;
            };
            drop(this.update(cx, |app, cx| {
                app.finish_form.mask_mode = MaskMode::External;
                app.finish_form.mask_path = Some(path);
                app.finish_form.mark_dirty();
                app.rebuild_auto_mask_preview();
                app.recompute_finish_status();
                cx.notify();
            }));
        })
        .detach();
    }

    /// Clear Finish input selection and preview.
    pub fn clear_finish_inputs(&mut self) {
        self.finish_form.inputs.clear();
        self.finish_form.crop_text.clear();
        self.finish_input_dims = None;
        self.crop_preset = Some(CropPreset::Full);
        self.input_preview_path = None;
        self.output_preview_path = None;
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Clear optional Finish mask selection.
    pub fn clear_mask(&mut self) {
        self.finish_form.mask_path = None;
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Open native multi-select picker for Prepare CR3 inputs.
    pub fn choose_prepare_inputs(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let files = pick_prepare_files().await;
            if files.is_empty() {
                return;
            }
            drop(this.update(cx, |app, cx| {
                let first = files.first().cloned();
                if app.prepare_form.output_dir.is_none()
                    && let Some(ref f) = first
                    && let Some(parent) = f.parent()
                {
                    app.prepare_form.output_dir = Some(parent.to_path_buf());
                }
                app.prepare_form.inputs = files;
                app.prepare_status = app.prepare_form.form_status();
                app.last_error = None;
                if let Some(path) = first {
                    app.prepare_preview_path = Some(path.clone());
                    app.request_preview(&path, cx);
                }
                cx.notify();
            }));
        })
        .detach();
    }

    /// Open native folder picker for Prepare output directory.
    pub fn choose_prepare_output_dir(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let Some(dir) = pick_output_folder().await else {
                return;
            };
            drop(this.update(cx, |app, cx| {
                app.prepare_form.output_dir = Some(dir);
                app.prepare_status = app.prepare_form.form_status();
                cx.notify();
            }));
        })
        .detach();
    }

    /// Clear Prepare input selection.
    pub fn clear_prepare_inputs(&mut self) {
        self.prepare_form.inputs.clear();
        self.prepare_preview_path = None;
        self.prepare_status = self.prepare_form.form_status();
    }

    /// Load and cache a preview texture off the UI thread.
    pub fn request_preview(&mut self, path: &Path, cx: &Context<'_, Self>) {
        let mtime = file_mtime(path);
        if self.preview_cache.get(path, mtime).is_some() {
            return;
        }
        self.preview_cache
            .insert(path.to_path_buf(), mtime, PreviewState::Loading);
        let (tx, rx) = async_channel::bounded(1);
        let path_for_worker = path.to_path_buf();
        drop(std::thread::spawn(move || {
            let state = load_preview_state(&path_for_worker, DEFAULT_PREVIEW_MAX_EDGE);
            drop(tx.send_blocking((path_for_worker, mtime, state)));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok((p, mt, state)) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    app.preview_cache.insert(p, mt, state);
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Submit validated Finish job(s), generating auto-center mask PNGs off-thread
    /// when [`MaskMode::AutoCenter`] is active.
    pub fn submit_finish_with_ctx(&mut self, cx: &Context<'_, Self>) {
        if self.finish_form.mask_mode != MaskMode::AutoCenter {
            self.submit_finish();
            return;
        }
        if self.job_service.is_none() {
            self.last_error = Some("Job service is not initialized.".to_string());
            return;
        }
        let requests = match build_finish_requests(&self.finish_form) {
            Ok(reqs) => reqs,
            Err(errors) => {
                self.last_error = errors
                    .first()
                    .map(|e| format!("{}: {}", e.field, e.message));
                return;
            }
        };
        let radius_pct = self.finish_form.auto_mask_radius_pct;
        let feather_pct = self.finish_form.auto_mask_feather_pct;
        let cached = self
            .finish_form
            .inputs
            .first()
            .cloned()
            .zip(self.finish_input_dims);
        self.last_error = None;
        self.last_notice = Some("Generating auto center mask...".to_string());
        self.submit_in_flight = true;

        let (tx, rx) = async_channel::bounded(1);
        drop(std::thread::spawn(move || {
            let result =
                populate_auto_center_masks(requests, cached.as_ref(), radius_pct, feather_pct);
            drop(tx.send_blocking(result));
        }));
        cx.spawn(async move |this, cx| {
            if let Ok(result) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    match result {
                        Ok(reqs) => app.enqueue_finish_requests(reqs),
                        Err(err) => {
                            app.submit_in_flight = false;
                            app.last_error = Some(err);
                        }
                    }
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Submit validated Finish job(s) to the attached [`JobService`].
    pub fn submit_finish(&mut self) {
        if self.job_service.is_none() {
            self.last_error = Some("Job service is not initialized.".to_string());
            return;
        }
        let requests = match build_finish_requests(&self.finish_form) {
            Ok(reqs) => reqs,
            Err(errors) => {
                self.last_error = errors
                    .first()
                    .map(|e| format!("{}: {}", e.field, e.message));
                return;
            }
        };
        let requests = if self.finish_form.mask_mode == MaskMode::AutoCenter {
            let cached = self
                .finish_form
                .inputs
                .first()
                .cloned()
                .zip(self.finish_input_dims);
            match populate_auto_center_masks(
                requests,
                cached.as_ref(),
                self.finish_form.auto_mask_radius_pct,
                self.finish_form.auto_mask_feather_pct,
            ) {
                Ok(reqs) => reqs,
                Err(err) => {
                    self.last_error = Some(err);
                    return;
                }
            }
        } else {
            requests
        };
        self.enqueue_finish_requests(requests);
    }

    fn enqueue_finish_requests(&mut self, requests: Vec<JobRequest>) {
        let Some(ref service) = self.job_service else {
            self.submit_in_flight = false;
            self.last_error = Some("Job service is not initialized.".to_string());
            return;
        };
        self.last_error = None;
        self.last_notice = Some(format!("Queued {} Finish job(s).", requests.len()));
        self.submit_in_flight = true;
        for req in requests {
            let title = match &req {
                JobRequest::Finish(f) => f
                    .input
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                JobRequest::Prepare(p) => p
                    .input
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            };
            let id = service.submit(req);
            self.queue.enqueue(id, title, "Finish".to_string());
        }
    }

    /// Save the current auto-center mask to a user-chosen PNG file off the UI thread.
    pub fn save_auto_mask_preview(cx: &Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let Some(out_path) = pick_save_mask_path().await else {
                return;
            };
            let snapshot = this.update(cx, |app, _cx| {
                let dims = app.finish_input_dims.unwrap_or((1200, 800));
                let crop = parse_crop_rect_opt(&app.finish_form.crop_text);
                (
                    dims,
                    crop,
                    app.finish_form.auto_mask_radius_pct,
                    app.finish_form.auto_mask_feather_pct,
                )
            });
            let Ok((dims, crop, radius_pct, feather_pct)) = snapshot else {
                return;
            };
            let (tx, rx) = async_channel::bounded(1);
            let worker_out = out_path.clone();
            drop(std::thread::spawn(move || {
                let result = write_auto_mask_png(&worker_out, dims, crop, radius_pct, feather_pct);
                drop(tx.send_blocking(result));
            }));
            if let Ok(result) = rx.recv().await {
                drop(this.update(cx, |app, cx| {
                    match result {
                        Ok(()) => {
                            app.last_error = None;
                            app.last_notice = Some(format!(
                                "Saved mask preview to {}",
                                out_path.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                        Err(err) => {
                            app.last_error = Some(err);
                        }
                    }
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// Submit validated Prepare job(s) to the attached [`JobService`].
    pub fn submit_prepare(&mut self) {
        let Some(ref service) = self.job_service else {
            self.last_error = Some("Job service is not initialized.".to_string());
            return;
        };
        let (config, policy) = match self.prepare_form.validate_fields() {
            Ok(pair) => pair,
            Err(errors) => {
                self.last_error = errors
                    .first()
                    .map(|e| format!("{}: {}", e.field, e.message));
                return;
            }
        };
        let Some(out_dir) = self.prepare_form.output_dir.clone() else {
            self.last_error = Some("Select an output folder for Prepare.".to_string());
            return;
        };
        self.last_error = None;
        self.submit_in_flight = true;
        let count = self.prepare_form.inputs.len();
        self.last_notice = Some(format!("Queued {count} Prepare job(s)."));
        for input in &self.prepare_form.inputs {
            let title = input
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let req = JobRequest::Prepare(PrepareRequest {
                input: input.clone(),
                output_dir: out_dir.clone(),
                preset_ref: None,
                preset_file: None,
                overrides: PrepareOverrides {
                    overlap: Some(config.overlap),
                    keep_orientation: None,
                },
                policy,
                execution_provider: self.prepare_form.ep,
                model_dir: None,
            });
            let id = service.submit(req);
            self.queue.enqueue(id, title, "Prepare".to_string());
        }
    }

    /// Cancel all currently active or queued jobs.
    pub fn cancel_active_jobs(&self) {
        if let Some(ref service) = self.job_service {
            for item in self.queue.items() {
                if !item.status.is_terminal() {
                    service.cancel(item.id);
                }
            }
        }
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

    /// Number of installed verified models.
    pub const fn installed_models_count(&self) -> usize {
        self.installed_models_count
    }

    /// Total number of pinned models in the registry.
    pub const fn total_models_count(&self) -> usize {
        self.total_models_count
    }

    /// Number of required models reported missing or mismatched.
    pub const fn missing_models_count(&self) -> usize {
        self.missing_models_count
    }

    /// Whether a model import is currently running.
    pub const fn installing_models(&self) -> bool {
        self.installing_models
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

    /// Step Finish overlap by `delta` pixels (clamped to valid multiple of 8).
    pub fn step_finish_overlap(&mut self, delta: i32) {
        let cur = self
            .finish_form
            .overlap_text
            .trim()
            .parse::<i32>()
            .unwrap_or(64);
        let max = i32::try_from(self.finish_form.model.tile() / 2).unwrap_or(256);
        let next = (cur + delta).clamp(8, max);
        self.finish_form.overlap_text = next.to_string();
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Finish detail amount by `delta` (`0..=100`).
    pub fn step_detail_amount(&mut self, delta: i32) {
        let cur = self
            .finish_form
            .detail_amount_text
            .trim()
            .parse::<i32>()
            .unwrap_or(20);
        self.finish_form.detail_amount_text = (cur + delta).clamp(0, 100).to_string();
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Finish detail radius by `delta` centipixels (`0.20..=2.00 px`).
    pub fn step_detail_radius(&mut self, delta_centipx: i32) {
        let cur = parse_centipx(&self.finish_form.detail_radius_text, 20, 200)
            .map_or(80, |v| i32::try_from(v).unwrap_or(80));
        let next = (cur + delta_centipx).clamp(20, 200);
        self.finish_form.detail_radius_text = format!("{}.{:02}", next / 100, next % 100);
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Finish detail threshold by `delta` (`0..=16`).
    pub fn step_detail_threshold(&mut self, delta: i32) {
        let cur = self
            .finish_form
            .detail_threshold_text
            .trim()
            .parse::<i32>()
            .unwrap_or(2);
        self.finish_form.detail_threshold_text = (cur + delta).clamp(0, 16).to_string();
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Finish mask strength by `delta` (`0..=100`).
    pub fn step_mask_strength(&mut self, delta: i32) {
        let cur = self
            .finish_form
            .mask_strength_text
            .trim()
            .parse::<i32>()
            .unwrap_or(100);
        self.finish_form.mask_strength_text = (cur + delta).clamp(0, 100).to_string();
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Finish mask feather by `delta` centipixels (`0.00..=64.00 px`).
    pub fn step_mask_feather(&mut self, delta_centipx: i32) {
        let cur = parse_centipx(&self.finish_form.mask_feather_text, 0, 6400)
            .map_or(800, |v| i32::try_from(v).unwrap_or(800));
        let next = (cur + delta_centipx).clamp(0, 6400);
        self.finish_form.mask_feather_text = format!("{}.{:02}", next / 100, next % 100);
        self.finish_form.mark_dirty();
        self.recompute_finish_status();
    }

    /// Step Prepare overlap by `delta` sensor pixels (`16..=512`, multiple of 16).
    pub fn step_prepare_overlap(&mut self, delta: i32) {
        let cur = self
            .prepare_form
            .overlap_text
            .trim()
            .parse::<i32>()
            .unwrap_or(64);
        self.prepare_form.overlap_text = (cur + delta).clamp(16, 512).to_string();
        self.prepare_status = self.prepare_form.form_status();
    }

    /// Set execution provider for both workflows.
    pub const fn set_execution_provider(&mut self, ep: ExecutionProvider) {
        self.finish_form.ep = ep;
        self.prepare_form.ep = ep;
    }

    /// Active execution provider.
    pub const fn execution_provider(&self) -> ExecutionProvider {
        self.finish_form.ep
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

    /// Whether educational guide notes are shown under options.
    pub const fn show_help(&self) -> bool {
        self.show_help
    }

    /// Toggle educational guide notes under options.
    pub const fn toggle_help(&mut self) {
        self.show_help = !self.show_help;
    }

    /// Cached dimensions `(width, height)` of the first selected Finish input.
    pub const fn finish_input_dims(&self) -> Option<(u32, u32)> {
        self.finish_input_dims
    }

    /// Currently highlighted crop preset, if any.
    pub const fn crop_preset(&self) -> Option<CropPreset> {
        self.crop_preset
    }

    /// Inline preview thumbnail for [`MaskMode::AutoCenter`], if active.
    pub const fn auto_mask_preview(&self) -> Option<&Arc<RenderImage>> {
        self.auto_mask_preview.as_ref()
    }

    /// Apply a visual crop preset (`Full`, `Center 75%`, `Center 50%`, `Center 25%`).
    pub fn set_crop_preset(&mut self, preset: CropPreset) {
        self.crop_preset = Some(preset);
        if preset == CropPreset::Full {
            self.finish_form.crop_text.clear();
        } else if let Some(dims) = self.finish_input_dims {
            self.finish_form.crop_text =
                apply_crop_preset(dims, preset).map_or_else(String::new, format_crop_rect);
        }
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Step active crop `X` offset by `delta` pixels, clamped within input bounds.
    pub fn step_crop_x(&mut self, delta: i32) {
        self.update_crop_rect(|c, (w, _h)| {
            let max_x = i64::from(w.saturating_sub(c.width));
            let next_x = (i64::from(c.x) + i64::from(delta)).clamp(0, max_x);
            CropRect {
                x: u32::try_from(next_x).unwrap_or(0),
                ..c
            }
        });
    }

    /// Step active crop `Y` offset by `delta` pixels, clamped within input bounds.
    pub fn step_crop_y(&mut self, delta: i32) {
        self.update_crop_rect(|c, (_w, h)| {
            let max_y = i64::from(h.saturating_sub(c.height));
            let next_y = (i64::from(c.y) + i64::from(delta)).clamp(0, max_y);
            CropRect {
                y: u32::try_from(next_y).unwrap_or(0),
                ..c
            }
        });
    }

    /// Step active crop width by `delta` pixels, clamped within input bounds.
    pub fn step_crop_width(&mut self, delta: i32) {
        self.update_crop_rect(|c, (w, _h)| {
            let max_w = i64::from(w.saturating_sub(c.x)).max(1);
            let next_w = (i64::from(c.width) + i64::from(delta)).clamp(1, max_w);
            CropRect {
                width: u32::try_from(next_w).unwrap_or(1),
                ..c
            }
        });
    }

    /// Step active crop height by `delta` pixels, clamped within input bounds.
    pub fn step_crop_height(&mut self, delta: i32) {
        self.update_crop_rect(|c, (_w, h)| {
            let max_h = i64::from(h.saturating_sub(c.y)).max(1);
            let next_h = (i64::from(c.height) + i64::from(delta)).clamp(1, max_h);
            CropRect {
                height: u32::try_from(next_h).unwrap_or(1),
                ..c
            }
        });
    }

    fn update_crop_rect(&mut self, update: impl FnOnce(CropRect, (u32, u32)) -> CropRect) {
        let Some(dims) = self.finish_input_dims else {
            return;
        };
        if dims.0 == 0 || dims.1 == 0 {
            return;
        }
        let current = parse_crop_rect_opt(&self.finish_form.crop_text).unwrap_or(CropRect {
            x: 0,
            y: 0,
            width: dims.0,
            height: dims.1,
        });
        let next = update(current, dims);
        self.crop_preset = None;
        self.finish_form.crop_text = format_crop_rect(next);
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Switch the Finish subject mask mode.
    pub fn set_mask_mode(&mut self, mode: MaskMode) {
        self.finish_form.mask_mode = mode;
        if mode == MaskMode::WholeImage {
            self.finish_form.mask_path = None;
        }
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Step auto-center mask inner radius percentage (`5..=100`).
    pub fn step_auto_mask_radius(&mut self, delta: i32) {
        let cur = i32::try_from(self.finish_form.auto_mask_radius_pct).unwrap_or(50);
        let next = (cur + delta).clamp(5, 100);
        self.finish_form.auto_mask_radius_pct = u32::try_from(next).unwrap_or(50);
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    /// Step auto-center mask cosine feather percentage (`0..=100`).
    pub fn step_auto_mask_feather(&mut self, delta: i32) {
        let cur = i32::try_from(self.finish_form.auto_mask_feather_pct).unwrap_or(25);
        let next = (cur + delta).clamp(0, 100);
        self.finish_form.auto_mask_feather_pct = u32::try_from(next).unwrap_or(25);
        self.finish_form.mark_dirty();
        self.rebuild_auto_mask_preview();
        self.recompute_finish_status();
    }

    fn rebuild_auto_mask_preview(&mut self) {
        if self.finish_form.mask_mode != MaskMode::AutoCenter {
            self.auto_mask_preview = None;
            return;
        }
        let crop = parse_crop_rect_opt(&self.finish_form.crop_text);
        self.auto_mask_preview = build_mask_preview_image(
            self.finish_input_dims,
            crop,
            self.finish_form.auto_mask_radius_pct,
            self.finish_form.auto_mask_feather_pct,
        )
        .map(Arc::new);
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

    /// Current preview layout mode.
    pub const fn preview_layout(&self) -> PreviewLayout {
        self.preview_layout
    }

    /// Set preview layout mode.
    pub const fn set_preview_layout(&mut self, layout: PreviewLayout) {
        self.preview_layout = layout;
    }

    /// Look up the cached preview state for a path, if present.
    pub fn preview_state_for(&self, path: Option<&PathBuf>) -> Option<&PreviewState> {
        let p = path?;
        self.preview_cache.peek(p)
    }

    /// Path of the current Finish input preview.
    pub const fn input_preview_path(&self) -> Option<&PathBuf> {
        self.input_preview_path.as_ref()
    }

    /// Path of the current Finish output preview.
    pub const fn output_preview_path(&self) -> Option<&PathBuf> {
        self.output_preview_path.as_ref()
    }

    /// Path of the current Prepare preview.
    pub const fn prepare_preview_path(&self) -> Option<&PathBuf> {
        self.prepare_preview_path.as_ref()
    }

    /// Latest error banner message, if any.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Latest success/info notice message, if any.
    pub fn last_notice(&self) -> Option<&str> {
        self.last_notice.as_deref()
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

fn populate_auto_center_masks(
    mut requests: Vec<JobRequest>,
    cached: Option<&(PathBuf, (u32, u32))>,
    radius_pct: u32,
    feather_pct: u32,
) -> Result<Vec<JobRequest>, String> {
    for req in &mut requests {
        if let JobRequest::Finish(finish_req) = req {
            let dims = match cached {
                Some((path, dims)) if path == &finish_req.input => *dims,
                _ => {
                    let d = read_finish_dims(&finish_req.input).map_err(|e| {
                        format!(
                            "failed to read dimensions for auto center mask ({}): {e}",
                            finish_req.input.display()
                        )
                    })?;
                    (d.width(), d.height())
                }
            };
            let temp_path = next_auto_mask_temp_path();
            write_auto_mask_png(
                &temp_path,
                dims,
                finish_req.overrides.crop,
                radius_pct,
                feather_pct,
            )?;
            finish_req.mask = Some(temp_path);
        }
    }
    Ok(requests)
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

    #[test]
    fn steppers_clamp_to_valid_ranges() {
        let mut app = BirdApp::new();
        app.step_detail_amount(-50);
        assert_eq!(app.finish_form().detail_amount_text, "0");
        app.step_detail_amount(200);
        assert_eq!(app.finish_form().detail_amount_text, "100");
        app.step_detail_radius(-500);
        assert_eq!(app.finish_form().detail_radius_text, "0.20");
        app.step_detail_radius(500);
        assert_eq!(app.finish_form().detail_radius_text, "2.00");
        app.step_auto_mask_radius(-200);
        assert_eq!(app.finish_form().auto_mask_radius_pct, 5);
        app.step_auto_mask_radius(200);
        assert_eq!(app.finish_form().auto_mask_radius_pct, 100);
        app.step_auto_mask_feather(-50);
        assert_eq!(app.finish_form().auto_mask_feather_pct, 0);
        app.step_auto_mask_feather(200);
        assert_eq!(app.finish_form().auto_mask_feather_pct, 100);
    }

    #[test]
    fn show_help_defaults_true_and_toggles() {
        let mut app = BirdApp::new();
        assert!(app.show_help());
        app.toggle_help();
        assert!(!app.show_help());
        app.toggle_help();
        assert!(app.show_help());
    }

    #[test]
    fn crop_preset_and_steppers_clamp_to_input_dims() {
        let mut app = BirdApp::new();
        app.finish_input_dims = Some((1000, 800));
        app.set_crop_preset(CropPreset::Center50);
        assert_eq!(app.finish_form().crop_text, "250,200,500,400");

        app.step_crop_x(1000);
        assert_eq!(app.finish_form().crop_text, "500,200,500,400");
        app.step_crop_width(1000);
        assert_eq!(app.finish_form().crop_text, "500,200,500,400");
        app.step_crop_y(-1000);
        assert_eq!(app.finish_form().crop_text, "500,0,500,400");
        app.step_crop_height(-1000);
        assert_eq!(app.finish_form().crop_text, "500,0,500,1");

        app.set_crop_preset(CropPreset::Full);
        assert_eq!(app.finish_form().crop_text, "");
    }
}
