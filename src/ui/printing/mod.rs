//! Modern two-panel print dialog with reactive debounced preview, real printer capabilities,
//! per-printer profiles, Save-as-PDF, and isolated subprocess execution.
mod preview;
mod progress;
mod settings;

use super::*;
use crate::desktop::dialogs::PendingDialog;
use crate::desktop::printing::{self, PrintJobStatus, SupervisedPrintJob, WorkerStartRequest};
use crabpdf_application::printing::{
    DocumentPrintSource, ExecutionBackend, PageSelection, PrintJobState, PrintPlan, PrintSettings,
    PrinterCapabilities, PrinterProfile,
};
use crabpdf_core::document::{Bounds, DocumentId, PageSize, ReaderError};
use crabpdf_runtime::pdfium::export::{PrintPermission, PrintSourceInfo};
use crabpdf_runtime::printing::{
    CancelToken, PreviewCache, PreviewGeneration, PreviewKey, PreviewRaster, PrintSnapshot,
    cleanup_stale_print_dirs, prioritized_preview_faces,
};
use preview::{PreviewPanelState, show_preview_panel};
use progress::show_footer;
use settings::show_settings_panel;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(90);
const PREVIEW_MAX_SIDE_PX: u32 = 760;

struct PendingSnapshot {
    snapshot: PrintSnapshot,
    plan: PrintPlan,
    title: String,
    save_pdf_output: Option<PathBuf>,
    cancel: CancelToken,
    receiver: mpsc::Receiver<Result<(), ReaderError>>,
}

struct PendingPreviewJob {
    key: PreviewKey,
    receiver: mpsc::Receiver<Result<PreviewRaster, ReaderError>>,
}

pub(super) struct PrintDialog {
    pub(super) open: bool,
    document: Option<DocumentId>,
    document_revision: u64,
    source_info: Option<PrintSourceInfo>,
    source_info_rx: Option<mpsc::Receiver<Result<PrintSourceInfo, ReaderError>>>,
    source_error: Option<String>,
    settings: PrintSettings,
    printers: Vec<PrinterCapabilities>,
    capabilities_cache: HashMap<String, PrinterCapabilities>,
    discovery_rx: Option<mpsc::Receiver<std::io::Result<Vec<PrinterCapabilities>>>>,
    caps_rx: Option<(String, mpsc::Receiver<std::io::Result<PrinterCapabilities>>)>,
    discovery_error: Option<String>,
    printers_loaded: bool,
    plan: Option<PrintPlan>,
    plan_error: Option<String>,
    plan_dirty_at: Option<Instant>,
    preview_state: PreviewPanelState,
    preview_gen: PreviewGeneration,
    preview_cache: PreviewCache,
    preview_textures: HashMap<PreviewKey, egui::TextureHandle>,
    preview_pending: Vec<PendingPreviewJob>,
    preview_cancel: CancelToken,
    save_pdf_dialog: Option<PendingDialog>,
    pending_snapshot: Option<PendingSnapshot>,
    active_job: Option<SupervisedPrintJob>,
    last_job_status: Option<PrintJobStatus>,
    next_job_id: u64,
    message: Option<String>,
    cleaned_stale_dirs: bool,
}

impl Default for PrintDialog {
    fn default() -> Self {
        Self {
            open: false,
            document: None,
            document_revision: 0,
            source_info: None,
            source_info_rx: None,
            source_error: None,
            settings: PrintSettings::default(),
            printers: vec![PrinterCapabilities::save_as_pdf()],
            capabilities_cache: HashMap::new(),
            discovery_rx: None,
            caps_rx: None,
            discovery_error: None,
            printers_loaded: false,
            plan: None,
            plan_error: None,
            plan_dirty_at: None,
            preview_state: PreviewPanelState::default(),
            preview_gen: PreviewGeneration::new(),
            preview_cache: PreviewCache::default(),
            preview_textures: HashMap::new(),
            preview_pending: Vec::new(),
            preview_cancel: CancelToken::new(),
            save_pdf_dialog: None,
            pending_snapshot: None,
            active_job: None,
            last_job_status: None,
            next_job_id: 1,
            message: None,
            cleaned_stale_dirs: false,
        }
    }
}

impl PrintDialog {
    fn discover_printers(&mut self, ctx: &egui::Context) {
        if self.discovery_rx.is_some() {
            return;
        }
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        self.discovery_error = None;
        match std::thread::Builder::new()
            .name("crabpdf-printers".into())
            .spawn(move || {
                let _ = send.send(printing::discover_printers());
                repaint.request_repaint();
            }) {
            Ok(_) => self.discovery_rx = Some(receive),
            Err(error) => self.discovery_error = Some(error.to_string()),
        }
    }

    fn query_printer_capabilities(&mut self, ctx: &egui::Context, printer_name: String) {
        if self.capabilities_cache.contains_key(&printer_name) {
            return;
        }
        let save_pdf = PrinterCapabilities::save_as_pdf();
        if printer_name == save_pdf.printer_name {
            self.capabilities_cache.insert(printer_name, save_pdf);
            return;
        }
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        let query_name = printer_name.clone();
        if std::thread::Builder::new()
            .name("crabpdf-printer-caps".into())
            .spawn(move || {
                let _ = send.send(printing::query_capabilities(&query_name));
                repaint.request_repaint();
            })
            .is_ok()
        {
            self.caps_rx = Some((printer_name, receive));
        }
    }

    fn active_capabilities(&self) -> PrinterCapabilities {
        let name = if self.settings.printer_name.is_empty() {
            self.printers
                .iter()
                .find(|p| p.is_default)
                .map(|p| p.printer_name.as_str())
                .unwrap_or("")
        } else {
            self.settings.printer_name.as_str()
        };
        if let Some(caps) = self.capabilities_cache.get(name) {
            return caps.clone();
        }
        if let Some(caps) = self.printers.iter().find(|p| p.printer_name == name) {
            return caps.clone();
        }
        PrinterCapabilities::unknown(name, name)
    }

    fn mark_plan_dirty(&mut self) {
        self.plan_dirty_at = Some(Instant::now() + PREVIEW_DEBOUNCE);
        self.preview_cancel.cancel();
        self.preview_cancel = CancelToken::new();
        self.preview_pending.clear();
    }

    fn rebuild_plan_now(&mut self, current_page: usize, fallback_sizes: &[PageSize]) {
        self.plan_dirty_at = None;
        let Some(doc_id) = self.document else {
            self.plan = None;
            return;
        };
        let caps = self.active_capabilities();
        let (sizes, rev, has_marks, is_native_pdf) = if let Some(info) = &self.source_info {
            (
                info.page_sizes.as_slice(),
                info.revision,
                info.has_unsaved_marks,
                info.is_native_pdf,
            )
        } else {
            (fallback_sizes, self.document_revision, false, true)
        };
        if sizes.is_empty() {
            self.plan = None;
            return;
        }
        let source = DocumentPrintSource {
            document_id: doc_id,
            revision: rev,
            page_sizes_pt: sizes,
            current_page,
            has_unsaved_marks: has_marks,
            is_native_pdf,
        };
        match PrintPlan::build(&source, &self.settings, &caps) {
            Ok(plan) => {
                let generation = self.preview_gen.advance();
                self.preview_cache.invalidate_stale_generations(generation);
                self.preview_textures
                    .retain(|k, _| k.plan_generation == generation);
                self.preview_pending.clear();
                self.preview_cancel.cancel();
                self.preview_cancel = CancelToken::new();
                if plan.total_faces > 0 && self.preview_state.current_face >= plan.total_faces {
                    self.preview_state.current_face = plan.total_faces - 1;
                }
                self.plan = Some(plan);
                self.plan_error = None;
            }
            Err(err) => {
                self.plan = None;
                self.plan_error = Some(err);
            }
        }
    }

    /// Legacy compatibility hook retained for `WorkerEvent::PrintPrepared`.
    pub(super) fn prepared(
        &mut self,
        _ctx: &egui::Context,
        _document: DocumentId,
        result: Result<(), ReaderError>,
    ) {
        if let Err(error) = result {
            self.message = Some(error.to_string());
        }
    }

    fn cancel_active(&mut self) {
        if let Some(snap) = &self.pending_snapshot {
            snap.cancel.cancel();
        }
        self.pending_snapshot = None;
        if let Some(job) = &mut self.active_job {
            job.cancel();
        }
    }
}

impl ReaderApp {
    pub(super) fn open_print(&mut self, ctx: &egui::Context) {
        if !self.printing.cleaned_stale_dirs {
            self.printing.cleaned_stale_dirs = true;
            let data_dir = self.app_paths.data.clone();
            let _ = std::thread::Builder::new()
                .name("crabpdf-print-janitor".into())
                .spawn(move || {
                    let _ = cleanup_stale_print_dirs(&data_dir, Duration::from_secs(3600));
                });
        }
        self.printing.open = true;
        self.printing.message = None;
        self.printing.discover_printers(ctx);
        if let Some(tab) = self.tabs.get(self.active)
            && !self.home
            && let Some(doc) = tab.reader.state.document.as_ref()
        {
            if self.printing.document != Some(doc.id) {
                self.printing.document = Some(doc.id);
                self.printing.document_revision = tab.reader.state.content_revision;
                self.printing.source_info = None;
                self.printing.source_error = None;
                self.printing.preview_state.current_face = 0;
                self.printing.settings.selection = PageSelection::All;
            }
            if let Some(worker) = &self.worker
                && let Ok(rx) = worker.print_source_info(doc.id)
            {
                self.printing.source_info_rx = Some(rx);
            }
            // Apply saved profile for current printer if available.
            if let Some(profile) = self
                .preferences
                .printer_profile(&self.printing.settings.printer_name)
                .cloned()
            {
                profile.apply_to(&mut self.printing.settings);
            }
            self.printing.plan_dirty_at = Some(Instant::now());
        }
        ctx.request_repaint();
    }

    pub(super) fn show_printing(&mut self, ctx: &egui::Context) {
        // 1. Poll background jobs even if dialog was closed so state transitions & cleanup complete.
        self.poll_print_background(ctx);

        if !self.printing.open {
            return;
        }

        // Gather active document info
        let active_doc = (!self.home)
            .then(|| self.tabs.get(self.active))
            .flatten()
            .and_then(|tab| {
                let doc = tab.reader.state.document.as_ref()?;
                let fallback_sizes: Vec<PageSize> = tab
                    .reader
                    .state
                    .page_sizes
                    .iter()
                    .map(|opt| {
                        opt.unwrap_or(PageSize {
                            width: 595.2756,
                            height: 841.8898,
                        })
                    })
                    .collect();
                Some((
                    doc.id,
                    tab.reader.state.content_revision,
                    doc.page,
                    doc.info.page_count,
                    doc.info.file_name(),
                    fallback_sizes,
                ))
            });

        // Detect active tab switch or document revision change
        if let Some((doc_id, rev, current_page, _, _, ref fallback_sizes)) = active_doc {
            if self.printing.document != Some(doc_id) || self.printing.document_revision != rev {
                self.printing.document = Some(doc_id);
                self.printing.document_revision = rev;
                self.printing.source_info = None;
                self.printing.source_error = None;
                self.printing.preview_cache.invalidate_document(doc_id);
                self.printing.preview_textures.clear();
                self.printing.preview_state.current_face = 0;
                if let Some(worker) = &self.worker
                    && let Ok(rx) = worker.print_source_info(doc_id)
                {
                    self.printing.source_info_rx = Some(rx);
                }
                self.printing.rebuild_plan_now(current_page, fallback_sizes);
            } else if let Some(due) = self.printing.plan_dirty_at {
                if Instant::now() >= due {
                    self.printing.rebuild_plan_now(current_page, fallback_sizes);
                } else {
                    ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
                }
            } else if self.printing.plan.is_none() && self.printing.plan_error.is_none() {
                self.printing.rebuild_plan_now(current_page, fallback_sizes);
            }
        }

        // Compute optional selected text region for "Región seleccionada" printing
        let selection_region = self.current_selection_bounds();

        // Schedule reactive preview renders for visible face + bounded 2 neighbors
        self.schedule_print_previews();

        // Handle keyboard navigation inside print dialog when no text field has focus
        if !ctx.text_edit_focused() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                self.printing.preview_state.current_face =
                    self.printing.preview_state.current_face.saturating_sub(1);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
                && let Some(plan) = &self.printing.plan
                && self.printing.preview_state.current_face + 1 < plan.total_faces
            {
                self.printing.preview_state.current_face += 1;
            }
        }

        let screen = ctx.content_rect();
        let win_w = (screen.width() - 48.0).clamp(520.0, 960.0);
        let win_h = (screen.height() - 64.0).clamp(420.0, 660.0);
        let mut open = true;
        let mut start_print = false;
        let mut cancel_job = false;
        let mut close_dialog = false;
        let mut refresh_printers = false;
        let mut switched_printer: Option<String> = None;
        let mut save_profile = false;
        let mut settings_changed = false;

        let active_caps = self.printing.active_capabilities();
        let has_saved_profile = self
            .preferences
            .printer_profile(&self.printing.settings.printer_name)
            .is_some();

        egui::Window::new("Imprimir")
            .id(egui::Id::new("crabpdf-print-dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(egui::vec2(win_w, win_h))
            .constrain(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let Some((doc_id, _rev, current_page, total_pages, _title, _)) = &active_doc else {
                    ui.label("Abre un documento para imprimir.");
                    return;
                };

                if let Some(info) = &self.printing.source_info
                    && info.permission == PrintPermission::Denied
                {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Este documento PDF restringe la impresión según sus permisos de seguridad.",
                    );
                    return;
                }
                if let Some(err) = &self.printing.source_error {
                    ui.colored_label(ui.visuals().warn_fg_color, err);
                }

                // Footer reserved height (derived from fixed win_h to prevent frame-to-frame growth)
                let footer_h = if self.printing.active_job.is_some()
                    || self.printing.pending_snapshot.is_some()
                {
                    86.0
                } else {
                    52.0
                };
                let body_h = (win_h - footer_h - 46.0).max(200.0);

                // Two-panel layout (left: reactive preview; right: real-capability settings)
                let avail_w = (win_w - 20.0).max(460.0);
                let narrow = avail_w < 640.0;
                let right_w = if narrow {
                    avail_w
                } else {
                    (avail_w * 0.42).clamp(300.0, 380.0)
                };
                let left_w = (avail_w - right_w - 22.0).max(220.0);

                let current_key = self.printing.plan.as_ref().map(|p| PreviewKey {
                    document_id: *doc_id,
                    document_revision: p.document_revision,
                    plan_generation: self.printing.preview_gen.current(),
                    face_index: self.printing.preview_state.current_face,
                    max_side_px: PREVIEW_MAX_SIDE_PX,
                });
                let texture = current_key
                    .as_ref()
                    .and_then(|k| self.printing.preview_textures.get(k));
                let preview_loading = current_key
                    .as_ref()
                    .is_some_and(|k| self.printing.preview_pending.iter().any(|p| p.key == *k));

                if narrow {
                    egui::ScrollArea::vertical()
                        .id_salt("print-narrow-scroll")
                        .max_height(body_h)
                        .show(ui, |ui| {
                            let res = show_settings_panel(
                                ui,
                                &mut self.printing.settings,
                                &self.printing.printers,
                                &active_caps,
                                self.printing.plan.as_ref(),
                                self.printing.plan_error.as_deref(),
                                self.printing.discovery_rx.is_some(),
                                self.printing.caps_rx.is_some(),
                                self.printing.discovery_error.as_deref(),
                                *current_page + 1,
                                *total_pages,
                                selection_region,
                                has_saved_profile,
                            );
                            settings_changed |= res.changed;
                            refresh_printers |= res.refresh_printers;
                            if res.printer_switched {
                                switched_printer = Some(self.printing.settings.printer_name.clone());
                            }
                            save_profile |= res.save_profile;
                        });
                } else {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(left_w, body_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                show_preview_panel(
                                    ui,
                                    &mut self.printing.preview_state,
                                    self.printing.plan.as_ref(),
                                    texture,
                                    preview_loading,
                                    self.printing.plan_error.as_deref(),
                                );
                            },
                        );
                        ui.separator();
                        ui.allocate_ui_with_layout(
                            egui::vec2(right_w, body_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("print-settings-scroll")
                                    .max_height(body_h)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_max_width((right_w - 14.0).max(240.0));
                                        let res = show_settings_panel(
                                            ui,
                                            &mut self.printing.settings,
                                            &self.printing.printers,
                                            &active_caps,
                                            self.printing.plan.as_ref(),
                                            self.printing.plan_error.as_deref(),
                                            self.printing.discovery_rx.is_some(),
                                            self.printing.caps_rx.is_some(),
                                            self.printing.discovery_error.as_deref(),
                                            *current_page + 1,
                                            *total_pages,
                                            selection_region,
                                            has_saved_profile,
                                        );
                                        settings_changed |= res.changed;
                                        refresh_printers |= res.refresh_printers;
                                        if res.printer_switched {
                                            switched_printer =
                                                Some(self.printing.settings.printer_name.clone());
                                        }
                                        save_profile |= res.save_profile;
                                    });
                            },
                        );
                    });
                }

                let job_status = self
                    .printing
                    .active_job
                    .as_ref()
                    .map(|j| &j.status)
                    .or(self.printing.last_job_status.as_ref());
                let can_print = self.printing.plan.is_some()
                    && self.printing.plan_error.is_none()
                    && self.printing.source_info.is_some()
                    && self.printing.active_job.is_none()
                    && self.printing.pending_snapshot.is_none()
                    && self.printing.save_pdf_dialog.is_none();
                let footer = show_footer(
                    ui,
                    self.printing.plan.as_ref(),
                    job_status,
                    self.printing.pending_snapshot.is_some(),
                    self.printing.message.as_deref(),
                    can_print,
                );
                start_print = footer.start_print;
                cancel_job = footer.cancel_job;
                close_dialog = footer.close_dialog;
            });

        self.printing.open = open && !close_dialog;

        if refresh_printers {
            self.printing.capabilities_cache.clear();
            self.printing.discover_printers(ctx);
        }
        if let Some(name) = switched_printer {
            if let Some(profile) = self.preferences.printer_profile(&name).cloned() {
                profile.apply_to(&mut self.printing.settings);
            }
            self.printing.query_printer_capabilities(ctx, name);
            settings_changed = true;
        }
        if save_profile {
            let profile = PrinterProfile::from_settings(&self.printing.settings);
            self.preferences.save_printer_profile(profile);
            self.schedule_save();
            self.printing.message = Some("Perfil guardado para esta impresora.".into());
        }
        if settings_changed {
            self.printing.mark_plan_dirty();
        }
        if cancel_job {
            self.printing.cancel_active();
        }
        if start_print
            && let Some((doc_id, _, _, _, title, _)) = active_doc
            && let Some(plan) = self.printing.plan.clone()
        {
            if plan.backend == ExecutionBackend::SavePdf {
                let stem = title.rsplit_once('.').map_or(title.as_str(), |(s, _)| s);
                self.printing.save_pdf_dialog = Some(PendingDialog::print_to_pdf(
                    doc_id,
                    format!("{stem}-impresion.pdf"),
                ));
            } else {
                self.launch_print_job(ctx, doc_id, title, plan, None);
            }
        }
    }

    fn poll_print_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.printing.source_info_rx {
            match rx.try_recv() {
                Ok(Ok(info)) => {
                    self.printing.source_info = Some(info);
                    self.printing.source_info_rx = None;
                    self.printing.plan_dirty_at = Some(Instant::now());
                }
                Ok(Err(err)) => {
                    self.printing.source_error = Some(err.to_string());
                    self.printing.source_info_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.printing.source_info_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.printing.discovery_rx {
            match rx.try_recv() {
                Ok(Ok(printers)) => {
                    let default_name = printers
                        .iter()
                        .find(|p| p.is_default)
                        .or_else(|| printers.first())
                        .map(|p| p.printer_name.clone())
                        .unwrap_or_default();
                    self.printing.printers = printers;
                    self.printing.printers_loaded = true;
                    self.printing.discovery_rx = None;
                    if self.printing.settings.printer_name.is_empty() && !default_name.is_empty() {
                        self.printing.settings.printer_name = default_name.clone();
                        if let Some(profile) =
                            self.preferences.printer_profile(&default_name).cloned()
                        {
                            profile.apply_to(&mut self.printing.settings);
                        }
                    }
                    let selected = self.printing.settings.printer_name.clone();
                    if !selected.is_empty() {
                        self.printing.query_printer_capabilities(ctx, selected);
                    }
                    self.printing.plan_dirty_at = Some(Instant::now());
                }
                Ok(Err(err)) => {
                    self.printing.discovery_error = Some(err.to_string());
                    self.printing.discovery_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.printing.discovery_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some((name, rx)) = &self.printing.caps_rx {
            match rx.try_recv() {
                Ok(Ok(caps)) => {
                    self.printing.capabilities_cache.insert(name.clone(), caps);
                    self.printing.caps_rx = None;
                    self.printing.plan_dirty_at = Some(Instant::now());
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.printing.caps_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Poll async Save-as-PDF dialog
        if let Some((_, paths)) = self
            .printing
            .save_pdf_dialog
            .as_mut()
            .and_then(|d| d.poll(ctx))
        {
            self.printing.save_pdf_dialog = None;
            if let Some(mut dest) = paths.into_iter().next()
                && let Some(doc_id) = self.printing.document
                && let Some(plan) = self.printing.plan.clone()
            {
                if dest.extension().is_none() {
                    dest.set_extension("pdf");
                }
                let title = self
                    .state()
                    .document
                    .as_ref()
                    .map(|d| d.info.file_name())
                    .unwrap_or_else(|| "Documento.pdf".into());
                self.launch_print_job(ctx, doc_id, title, plan, Some(dest));
            }
        }

        // Poll preview renders and upload completed faces into egui textures (discarding stale generations)
        let current_gen = self.printing.preview_gen.current();
        let mut ready = Vec::new();
        self.printing.preview_pending.retain(|job| {
            if job.key.plan_generation != current_gen {
                return false;
            }
            match job.receiver.try_recv() {
                Ok(Ok(raster)) => {
                    ready.push((job.key, raster));
                    false
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => false,
                Err(mpsc::TryRecvError::Empty) => true,
            }
        });
        for (key, raster) in ready {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [raster.width as usize, raster.height as usize],
                &raster.rgba,
            );
            let texture = ctx.load_texture(
                format!("print-preview-{}-{}", key.plan_generation, key.face_index),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.printing.preview_cache.insert(key, raster);
            self.printing.preview_textures.insert(key, texture);
        }

        // Poll snapshot export -> launch isolated `--print-worker`
        let finished_snapshot =
            self.printing.pending_snapshot.as_ref().and_then(|snap| {
                match snap.receiver.try_recv() {
                    Ok(res) => Some(res),
                    Err(mpsc::TryRecvError::Disconnected) => Some(Err(ReaderError::new(
                        ErrorKind::Worker,
                        "Se interrumpió la creación de la instantánea de impresión.",
                    ))),
                    Err(mpsc::TryRecvError::Empty) => None,
                }
            });
        if let Some(res) = finished_snapshot
            && let Some(pending) = self.printing.pending_snapshot.take()
        {
            if pending.cancel.is_cancelled() {
                self.printing.message = Some("Impresión cancelada.".into());
            } else {
                match res {
                    Ok(()) => self.spawn_supervised_worker(
                        ctx,
                        pending.snapshot,
                        pending.title,
                        pending.plan,
                        pending.save_pdf_output,
                    ),
                    Err(err) => self.printing.message = Some(err.to_string()),
                }
            }
        }

        // Poll active isolated print worker
        if let Some(job) = &mut self.printing.active_job {
            job.poll();
            if job.status.state.is_terminal() {
                let done = self.printing.active_job.take().unwrap();
                let status = done.status.clone();
                if status.state == PrintJobState::AcceptedBySpooler
                    || status.state == PrintJobState::Completed
                {
                    self.notice = Some(status.detail.clone());
                }
                self.printing.last_job_status = Some(status);
            }
        }
    }

    fn schedule_print_previews(&mut self) {
        let Some(plan) = &self.printing.plan else {
            return;
        };
        let Some(worker) = &self.worker else {
            return;
        };
        let generation = self.printing.preview_gen.current();
        let faces =
            prioritized_preview_faces(self.printing.preview_state.current_face, plan.total_faces);
        for face_idx in faces {
            let key = PreviewKey {
                document_id: plan.document_id,
                document_revision: plan.document_revision,
                plan_generation: generation,
                face_index: face_idx,
                max_side_px: PREVIEW_MAX_SIDE_PX,
            };
            if self.printing.preview_textures.contains_key(&key)
                || self.printing.preview_pending.iter().any(|p| p.key == key)
            {
                continue;
            }
            // Limit in-flight preview jobs to 2 to avoid queueing work behind rapid edits.
            if self.printing.preview_pending.len() >= 2 {
                break;
            }
            let Some(face) = plan.face_at(face_idx).cloned() else {
                continue;
            };
            if let Ok(rx) = worker.render_print_preview(
                plan.document_id,
                plan.document_revision,
                generation,
                self.printing.preview_gen.clone(),
                face_idx,
                face,
                PREVIEW_MAX_SIDE_PX,
                plan.color,
                plan.include_annotations,
                self.printing.preview_cancel.clone(),
            ) {
                self.printing
                    .preview_pending
                    .push(PendingPreviewJob { key, receiver: rx });
            }
        }
    }

    fn launch_print_job(
        &mut self,
        ctx: &egui::Context,
        doc_id: DocumentId,
        title: String,
        plan: PrintPlan,
        save_pdf_output: Option<PathBuf>,
    ) {
        self.printing.message = None;
        self.printing.last_job_status = None;
        let Some(info) = self.printing.source_info.clone() else {
            self.printing.message =
                Some("Espera a que carguen los metadatos del documento.".into());
            return;
        };
        if info.has_unsaved_marks || !info.is_native_pdf {
            let unique = getrandom::u64()
                .map(|n| format!("{n:016x}"))
                .unwrap_or_else(|_| format!("job-{}", self.printing.next_job_id));
            let snapshot = match PrintSnapshot::create_temporary(&self.app_paths.data, &unique) {
                Ok(s) => s,
                Err(err) => {
                    self.printing.message = Some(err.to_string());
                    return;
                }
            };
            let cancel = CancelToken::new();
            let Some(worker) = &self.worker else {
                self.printing.message = Some("El motor PDF no está disponible.".into());
                return;
            };
            match worker.export_print_snapshot(
                doc_id,
                snapshot.path().to_path_buf(),
                cancel.clone(),
            ) {
                Ok(receiver) => {
                    self.printing.pending_snapshot = Some(PendingSnapshot {
                        snapshot,
                        plan,
                        title,
                        save_pdf_output,
                        cancel,
                        receiver,
                    });
                }
                Err(err) => self.printing.message = Some(err.to_string()),
            }
        } else {
            let snapshot = PrintSnapshot::direct(info.source_path);
            self.spawn_supervised_worker(ctx, snapshot, title, plan, save_pdf_output);
        }
    }

    fn spawn_supervised_worker(
        &mut self,
        ctx: &egui::Context,
        snapshot: PrintSnapshot,
        title: String,
        plan: PrintPlan,
        save_pdf_output: Option<PathBuf>,
    ) {
        let job_id = self.printing.next_job_id;
        self.printing.next_job_id += 1;
        let is_temp = matches!(snapshot, PrintSnapshot::TemporaryCopy { .. });
        let expected_fp = match &snapshot {
            PrintSnapshot::DirectSource {
                expected_fingerprint,
                ..
            } => *expected_fingerprint,
            PrintSnapshot::TemporaryCopy { .. } => None,
        };
        let request = WorkerStartRequest {
            job_id,
            snapshot_path: snapshot.into_kept_path(),
            is_temporary_snapshot: is_temp,
            expected_fingerprint: expected_fp,
            document_title: title,
            plan,
            save_pdf_output,
            work_dir: self.app_paths.data.join("print-work"),
        };
        let repaint = ctx.clone();
        match SupervisedPrintJob::spawn(request, move || repaint.request_repaint()) {
            Ok(job) => {
                self.printing.active_job = Some(job);
            }
            Err(error) => {
                self.printing.message = Some(format!(
                    "No se pudo iniciar el proceso auxiliar de impresión: {error}"
                ));
            }
        }
    }

    fn current_selection_bounds(&mut self) -> Option<(usize, Bounds)> {
        let tab = self.tabs.get(self.active)?;
        let selection = tab.reader.selection.range().and_then(|r| r.single_page())?;
        let id = tab.reader.id;
        let content = self.need_content(id, selection.page)?;
        let mut bounds: Option<Bounds> = None;
        for glyph in content
            .glyphs
            .iter()
            .filter(|g| selection.contains(g.index))
        {
            if let Some(b) = glyph.bounds {
                bounds = Some(bounds.map_or(b, |a| Bounds {
                    left: a.left.min(b.left),
                    top: a.top.min(b.top),
                    right: a.right.max(b.right),
                    bottom: a.bottom.max(b.bottom),
                }));
            }
        }
        bounds.map(|b| (selection.page, b))
    }
}

#[cfg(test)]
mod tests {
    use crabpdf_application::printing::{PageSelection, PageSubset, resolve_pages};

    #[test]
    fn print_summary_counts_merged_ranges_and_requires_custom_input() {
        assert_eq!(
            resolve_pages(&PageSelection::All, PageSubset::All, false, 3, 10)
                .unwrap()
                .len(),
            10
        );
        assert_eq!(
            resolve_pages(&PageSelection::Current, PageSubset::All, false, 3, 10).unwrap(),
            vec![3]
        );
        assert!(
            resolve_pages(
                &PageSelection::Custom(" ".into()),
                PageSubset::All,
                false,
                3,
                10
            )
            .is_err()
        );
        assert!(
            resolve_pages(
                &PageSelection::Custom("3,11".into()),
                PageSubset::All,
                false,
                3,
                10
            )
            .is_err()
        );
        let custom = resolve_pages(
            &PageSelection::Custom("2,6-8,4-6".into()),
            PageSubset::All,
            false,
            3,
            10,
        )
        .unwrap();
        assert_eq!(custom, vec![1, 3, 4, 5, 6, 7]);
    }
}
