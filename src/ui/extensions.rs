//! Extension manager and user-selected page regions.
mod guide;
mod manager;
mod panels;
mod statistics;
mod timer;

pub(super) use manager::{card, palette, pill, primary};

use super::*;
use crate::desktop::extensions::{
    InstalledPackage, Inventory, Invocation, Repository, RunningExtension,
    catalog::{self, CatalogPackage},
};
use crabpdf_application::notebook::{MAX_NOTE_TEXT, Note, NoteAnchor, NoteKind};
use crabpdf_core::document::{Bounds, SelectionCapture};
use crabpdf_extension_api::catalog::valid_code;
use crabpdf_extension_api::{ExtensionCommand, ExtensionOutput, HostPanel, InputKind, Region};
use eframe::egui::{Color32, Rect, RichText, Stroke};
use std::{collections::BTreeMap, path::PathBuf, sync::mpsc};

enum ManagementResult {
    Packages(Inventory),
    Updates(Vec<CatalogPackage>),
    Installed(Inventory, PackageKey),
    Catalog(Box<CatalogPackage>),
    Preview(PathBuf, Box<crabpdf_extension_api::Manifest>),
}
type PackageKey = (String, String);
type DocumentRevision = (DocumentId, u64);

struct ExtensionRun {
    owner: PackageKey,
    document: Option<DocumentRevision>,
    origin: Option<NoteAnchor>,
    process: RunningExtension,
    cancelling: bool,
    discarded: bool,
}

struct ExtensionResult {
    document: Option<DocumentRevision>,
    origin: Option<NoteAnchor>,
    result: Result<ExtensionOutput, String>,
    reveal: bool,
}

struct HistoryEntry {
    owner: PackageKey,
    kind: crabpdf_extension_api::OutputKind,
    text: String,
}

fn package_key(package: &InstalledPackage) -> PackageKey {
    (
        package.manifest.id.clone(),
        package.manifest.version.clone(),
    )
}

#[derive(Default)]
pub(super) struct Extensions {
    pub open: bool,
    panels: panels::Panels,
    statistics: statistics::Statistics,
    guide: guide::ReadingGuide,
    loaded: bool,
    show_catalog_tab: bool,
    search_filter: String,
    focused: Option<PackageKey>,
    pending_remove: Option<PackageKey>,
    operation_label: &'static str,
    code: String,
    updates: Vec<CatalogPackage>,
    catalog_preview: Option<Box<CatalogPackage>>,
    inventory: Inventory,
    operation: Option<mpsc::Receiver<Result<ManagementResult, String>>>,
    picker: Option<crate::desktop::dialogs::PendingDialog>,
    preview: Option<(PathBuf, crabpdf_extension_api::Manifest)>,
    pub selecting: bool,
    pub(super) current_page_requested: bool,
    drag: Option<(DocumentId, usize, egui::Pos2)>,
    selected: Option<(DocumentRevision, usize, Bounds)>,
    capture: Option<SelectionCapture>,
    capture_preview: Option<egui::TextureHandle>,
    pending: Option<u64>,
    capture_error: Option<String>,
    focus_command: bool,
    command_button: Option<egui::Id>,
    serial: u64,
    running: Option<ExtensionRun>,
    results: BTreeMap<PackageKey, ExtensionResult>,
    history: Vec<HistoryEntry>,
    latest: Option<PackageKey>,
    pub(super) note_request: Option<(DocumentRevision, Note)>,
    message: Option<String>,
}

impl Extensions {
    pub fn result_text(&self) -> Option<&str> {
        self.results
            .get(self.latest.as_ref()?)?
            .result
            .as_ref()
            .ok()
            .map(|output| output.text.as_str())
    }

    fn busy(&self) -> bool {
        self.operation.is_some()
            || self.picker.is_some()
            || self.running.is_some()
            || self.pending.is_some()
    }

    fn manage(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> std::io::Result<ManagementResult> + Send + 'static,
    ) {
        self.message = None;
        let (send, recv) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("crabpdf-packages".into())
            .spawn(move || {
                let _ = send.send(work().map_err(|e| e.to_string()));
                ctx.request_repaint();
            }) {
            Ok(_) => self.operation = Some(recv),
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    pub(super) fn forget_document(&mut self, document: DocumentId) {
        self.statistics.forget(document);
    }

    pub(super) fn reader_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let mut selected = None;
        let mut open_manager = false;
        let mut has_tools = false;
        for package in self
            .inventory
            .packages
            .iter()
            .filter(|package| package.enabled)
        {
            has_tools = true;
            let id = &package.manifest.id;
            if let Some((timer, clock)) = self.panels.clock(id) {
                let tooltip = format!("{} · {}", package.manifest.name, timer.phase());
                if ui
                    .add(
                        egui::Button::new(RichText::new(clock).monospace())
                            .selected(self.panels.active.as_ref() == Some(id) || timer.running()),
                    )
                    .on_hover_text(tooltip)
                    .clicked()
                {
                    selected = Some(package.clone());
                }
                // Other timers remain accessible from the tool list.
                break;
            }
        }
        if has_tools && !compact {
            let colors = palette(ui);
            let active_id = self.panels.active.clone();
            ui.menu_button("Herramientas", |ui| {
                for &(rank, title) in manager::CATEGORIES {
                    let group: Vec<_> = self
                        .inventory
                        .packages
                        .iter()
                        .filter(|p| p.enabled && manager::category_rank(&p.manifest) == rank)
                        .collect();
                    if group.is_empty() {
                        continue;
                    }
                    ui.label(RichText::new(title).small().strong().color(colors.muted));
                    for package in group {
                        let is_active = active_id.as_deref() == Some(package.manifest.id.as_str());
                        let text = if is_active {
                            format!("● {}", package.manifest.name)
                        } else {
                            package.manifest.name.clone()
                        };
                        if ui.button(text).clicked() {
                            selected = Some(package.clone());
                            ui.close();
                        }
                    }
                    ui.separator();
                }
                if ui.button("Gestor de extensiones…").clicked() {
                    open_manager = true;
                    ui.close();
                }
            });
        }
        if open_manager {
            self.open = true;
        } else if let Some(package) = selected {
            self.toggle_tool(&package);
        }
    }

    pub(super) fn dock_visible(&self) -> bool {
        self.panels.active.is_some() && !self.open && !self.selecting
    }

    pub(super) fn command_has_focus(&self, ctx: &egui::Context) -> bool {
        self.dock_visible()
            && self
                .command_button
                .is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)))
    }

    fn route_selection(&mut self) {
        let mut eligible = self.inventory.packages.iter().filter(|package| {
            package.enabled
                && package
                    .manifest
                    .commands
                    .iter()
                    .any(|command| command.input != InputKind::None)
        });
        if self
            .panels
            .active
            .as_ref()
            .is_some_and(|id| eligible.clone().any(|package| &package.manifest.id == id))
        {
            return;
        }
        self.panels.close();
        if let Some(first) = eligible.next() {
            if eligible.next().is_some() {
                self.focused = Some(package_key(first));
                self.show_catalog_tab = false;
                self.preview = None;
            } else {
                self.panels.open(first);
            }
        }
    }

    pub(super) fn statistics_button(&mut self, ui: &mut egui::Ui) {
        if let Some(package) = self
            .inventory
            .packages
            .iter()
            .find(|p| p.enabled && p.manifest.panel == Some(HostPanel::ReadingStatistics))
            && ui.button("Estadísticas").clicked()
        {
            let package = package.clone();
            self.toggle_tool(&package);
        }
    }

    fn toggle_tool(&mut self, package: &InstalledPackage) {
        if self.panels.active.as_ref() == Some(&package.manifest.id) && !self.open {
            self.panels.close();
        } else {
            self.panels.open(package);
        }
        self.open = false;
    }

    pub(super) fn menu_entries(&mut self, ui: &mut egui::Ui) {
        let has_enabled = self
            .inventory
            .packages
            .iter()
            .any(|package| package.enabled);
        if !has_enabled {
            return;
        }
        let colors = palette(ui);
        let active_id = self.panels.active.clone();
        let mut selected = None;
        let mut close_active = false;
        for &(rank, title) in manager::CATEGORIES {
            let group: Vec<_> = self
                .inventory
                .packages
                .iter()
                .filter(|p| p.enabled && manager::category_rank(&p.manifest) == rank)
                .collect();
            if group.is_empty() {
                continue;
            }
            ui.separator();
            ui.label(RichText::new(title).small().strong().color(colors.muted));
            for package in group {
                let is_active = active_id.as_deref() == Some(package.manifest.id.as_str());
                let text = if is_active {
                    format!("● {}", package.manifest.name)
                } else {
                    package.manifest.name.clone()
                };
                if ui.button(text).clicked() {
                    selected = Some(package.clone());
                    ui.close();
                }
            }
        }
        if self.panels.active.is_some() {
            ui.separator();
            if ui.button("Cerrar panel abierto").clicked() {
                close_active = true;
                ui.close();
            }
        }
        if close_active {
            self.panels.close();
        } else if let Some(package) = selected {
            self.toggle_tool(&package);
        }
    }

    pub(super) fn active_pdf_panel(&self) -> Option<HostPanel> {
        if !self.dock_visible() {
            return None;
        }
        let id = self.panels.active.as_ref()?;
        let panel = self
            .inventory
            .packages
            .iter()
            .find(|package| package.enabled && &package.manifest.id == id)?
            .manifest
            .panel?;
        if matches!(panel, HostPanel::PdfOrganizer | HostPanel::PdfEditor) {
            Some(panel)
        } else {
            None
        }
    }

    pub(super) fn office_dock(
        &mut self,
        parent: &mut egui::Ui,
        data: &std::path::Path,
        body: impl FnOnce(&mut egui::Ui),
    ) {
        let Some(package) = self
            .inventory
            .packages
            .iter()
            .find(|package| {
                package.enabled && self.panels.active.as_ref() == Some(&package.manifest.id)
            })
            .cloned()
        else {
            return;
        };
        self.command_button = None;
        let colors = palette(parent);
        let width = (parent.available_width() * 0.49).clamp(160.0, 460.0);
        let mut close = false;
        let mut switch = None;
        let mut open_manager = false;
        egui::Panel::right("office-dock")
            .default_size(376.0_f32.min(width))
            .size_range(160.0..=width)
            .resizable(true)
            .frame(egui::Frame::NONE.fill(colors.surface).inner_margin(12))
            .show(parent, |ui| {
                (close, switch, open_manager) = self.dock_header(ui, &package, "office-dock-tool");
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("office-tool", &package.manifest.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        body(ui);
                        ui.add_space(6.0);
                        ui.separator();
                        self.panels.shortcuts(ui, &package.manifest.id, data);
                    });
            });
        if open_manager {
            self.open = true;
        } else if close {
            self.panels.close();
        } else if let Some(package) = switch {
            self.panels.open(&package);
        }
    }

    fn retain_results(&mut self) {
        self.results.retain(|key, _| {
            self.inventory
                .packages
                .iter()
                .any(|p| p.enabled && p.manifest.id == key.0 && p.manifest.version == key.1)
        });
        self.history.retain(|entry| {
            self.inventory.packages.iter().any(|p| {
                p.enabled && p.manifest.id == entry.owner.0 && p.manifest.version == entry.owner.1
            })
        });
    }

    fn show_capture_status(&self, ui: &mut egui::Ui) {
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Preparando el recorte…");
            });
        }
        if let Some(error) = &self.capture_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }

    fn show_run_status(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, key: &PackageKey) {
        let colors = palette(ui);
        if let Some(run) = &mut self.running
            && &run.owner == key
            && !run.discarded
        {
            ui.add_space(6.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if run.cancelling {
                        "Cancelando…"
                    } else {
                        "Ejecutando extensión…"
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!run.cancelling, egui::Button::new("Cancelar").small())
                            .clicked()
                        {
                            run.process.cancel();
                            run.cancelling = true;
                        }
                    });
                });
            });
        }

        let mut clear_result = false;
        if let Some(entry) = self.results.get_mut(key) {
            ui.add_space(6.0);
            let mut reveal_rect = None;
            card(ui, |ui| match &mut entry.result {
                Err(error) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Error al ejecutar")
                                .small()
                                .strong()
                                .color(ui.visuals().error_fg_color),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                clear_result = true;
                            }
                        });
                    });
                    let response = ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                    reveal_rect = Some(response);
                }
                Ok(output) => {
                    let chars = output.text.chars().count();
                    let words = output.text.split_whitespace().count();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(match output.kind {
                                crabpdf_extension_api::OutputKind::Text => "Resultado",
                                crabpdf_extension_api::OutputKind::Latex => "LaTeX",
                            })
                            .small()
                            .strong(),
                        );
                        ui.label(
                            RichText::new(format!("{chars} car. · {words} pal."))
                                .small()
                                .color(colors.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text("Limpiar resultado")
                                .clicked()
                            {
                                clear_result = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let response = egui::ScrollArea::vertical()
                        .id_salt("extension-output")
                        .max_height(152.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut output.text)
                                    .code_editor()
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY),
                            )
                        })
                        .inner;
                    reveal_rect = Some(response);
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, !output.text.is_empty(), "Copiar").clicked() {
                            ctx.copy_text(output.text.clone());
                        }
                        if output.kind == crabpdf_extension_api::OutputKind::Latex {
                            if ui
                                .add_enabled(
                                    !output.text.trim().is_empty(),
                                    egui::Button::new("$…$").small(),
                                )
                                .on_hover_text("Copiar como fórmula en línea ($…$)")
                                .clicked()
                            {
                                ctx.copy_text(format!("${}$", output.text.trim()));
                            }
                            if ui
                                .add_enabled(
                                    !output.text.trim().is_empty(),
                                    egui::Button::new("$$…$$").small(),
                                )
                                .on_hover_text("Copiar como bloque matemático ($$…$$)")
                                .clicked()
                            {
                                ctx.copy_text(format!("$$\n{}\n$$", output.text.trim()));
                            }
                        } else if ui
                            .add_enabled(
                                !output.text.trim().is_empty(),
                                egui::Button::new("Una línea").small(),
                            )
                            .on_hover_text("Copiar uniendo saltos de línea en un solo párrafo")
                            .clicked()
                        {
                            let joined: String =
                                output.text.split_whitespace().collect::<Vec<_>>().join(" ");
                            ctx.copy_text(joined);
                        }
                        if let (Some(document), Some(anchor)) = (entry.document, entry.origin)
                            && ui
                                .add_enabled(
                                    !output.text.trim().is_empty()
                                        && output.text.len() <= MAX_NOTE_TEXT,
                                    egui::Button::new("Guardar nota").small(),
                                )
                                .on_hover_text("Guardar este resultado en el cuaderno")
                                .clicked()
                        {
                            self.note_request = Some((
                                document,
                                Note {
                                    id: 0,
                                    kind: if output.kind == crabpdf_extension_api::OutputKind::Latex
                                    {
                                        NoteKind::Latex
                                    } else {
                                        NoteKind::Quote
                                    },
                                    anchor,
                                    excerpt: output.text.clone(),
                                    comment: String::new(),
                                },
                            ));
                        }
                    });
                }
            });
            if std::mem::take(&mut entry.reveal)
                && let Some(response) = reveal_rect
            {
                response.scroll_to_me(None);
            }
        }
        if clear_result {
            self.results.remove(key);
        }

        let recent: Vec<_> = self
            .history
            .iter()
            .filter(|entry| &entry.owner == key)
            .take(5)
            .collect();
        if !recent.is_empty() {
            ui.add_space(6.0);
            ui.collapsing(format!("Historial reciente ({})", recent.len()), |ui| {
                for entry in recent {
                    let preview: String = entry
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(36)
                        .collect();
                    let suffix = if entry.text.chars().count() > 36 {
                        "…"
                    } else {
                        ""
                    };
                    ui.horizontal(|ui| {
                        let tag = match entry.kind {
                            crabpdf_extension_api::OutputKind::Latex => "TeX",
                            crabpdf_extension_api::OutputKind::Text => "TXT",
                        };
                        ui.label(RichText::new(tag).small().monospace().color(colors.accent));
                        ui.label(RichText::new(format!("{preview}{suffix}")).small())
                            .on_hover_text(&entry.text);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Copiar").clicked() {
                                ctx.copy_text(entry.text.clone());
                            }
                        });
                    });
                }
            });
        }
    }

    fn run(
        &mut self,
        ctx: &egui::Context,
        repository: Repository,
        package: InstalledPackage,
        command: ExtensionCommand,
    ) {
        let document = if command.input == InputKind::None {
            None
        } else {
            self.selected.map(|(identity, _, _)| identity)
        };
        let input = if command.input == InputKind::None {
            Invocation {
                command,
                page: 1,
                region: Region {
                    left: 0.0,
                    top: 0.0,
                    right: 1.0,
                    bottom: 1.0,
                },
                text: String::new(),
                image: None,
            }
        } else {
            let (Some((_, page, bounds)), Some(capture)) = (self.selected, self.capture.as_ref())
            else {
                return;
            };
            let image = (command.input == InputKind::Region)
                .then(|| (capture.png.clone(), capture.width, capture.height));
            Invocation {
                command,
                page: page + 1,
                region: Region {
                    left: bounds.left,
                    top: bounds.top,
                    right: bounds.right,
                    bottom: bounds.bottom,
                },
                text: capture.text.clone(),
                image,
            }
        };
        let origin = document.and_then(|identity| {
            let (selected, page, region) = self.selected?;
            (selected == identity).then_some(NoteAnchor {
                first_page: page,
                last_page: page,
                region: Some(region),
            })
        });
        let owner = package_key(&package);
        self.latest = Some(owner.clone());
        self.results.remove(&owner);
        let repaint = ctx.clone();
        match RunningExtension::spawn(repository, package, input, move || {
            repaint.request_repaint()
        }) {
            Ok(process) => {
                self.running = Some(ExtensionRun {
                    owner,
                    document,
                    origin,
                    process,
                    cancelling: false,
                    discarded: false,
                });
            }
            Err(error) => {
                self.results.insert(
                    owner,
                    ExtensionResult {
                        document,
                        origin,
                        result: Err(error.to_string()),
                        reveal: true,
                    },
                );
            }
        }
    }

    fn invalidate_document(&mut self, identity: Option<DocumentRevision>) {
        if self
            .selected
            .is_some_and(|(selected, _, _)| Some(selected) != identity)
        {
            self.capture = None;
            self.capture_preview = None;
            self.pending = None;
            self.selected = None;
            self.capture_error = None;
        }
        if let Some(run) = &mut self.running
            && !run.discarded
            && run
                .document
                .is_some_and(|document| Some(document) != identity)
        {
            run.process.cancel();
            run.discarded = true;
        }
        self.results.retain(|_, entry| {
            entry
                .document
                .is_none_or(|document| Some(document) == identity)
        });
    }

    fn poll_run(&mut self) {
        if let Some(result) = self.running.as_ref().and_then(|run| run.process.poll()) {
            let run = self.running.take().expect("polled an active run");
            if !run.discarded {
                if let Ok(output) = &result
                    && !output.text.trim().is_empty()
                {
                    let duplicate = self
                        .history
                        .first()
                        .is_some_and(|last| last.owner == run.owner && last.text == output.text);
                    if !duplicate {
                        self.history.insert(
                            0,
                            HistoryEntry {
                                owner: run.owner.clone(),
                                kind: output.kind,
                                text: output.text.clone(),
                            },
                        );
                        self.history.truncate(15);
                    }
                }
                self.results.insert(
                    run.owner,
                    ExtensionResult {
                        document: run.document,
                        origin: run.origin,
                        result,
                        reveal: true,
                    },
                );
            }
        }
    }

    pub(super) fn close_tool(&mut self) -> bool {
        self.panels.close()
    }

    pub fn cancel_selection(&mut self) -> bool {
        let selecting = self.selecting;
        self.selecting = false;
        self.drag = None;
        selecting
    }
}

impl ReaderApp {
    pub(super) fn start_extension_area(&mut self, ctx: &egui::Context) {
        if self.extensions.busy() {
            return;
        }
        self.snapshot.cancel();
        self.extensions_open(ctx);
        self.extensions.selecting = true;
        self.extensions.open = false;
        self.extensions.drag = None;
        self.extensions.capture = None;
        self.extensions.capture_preview = None;
        self.extensions.capture_error = None;
        self.extensions.selected = None;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.view.selection_drag = None;
        }
    }

    pub(super) fn extensions_open(&mut self, ctx: &egui::Context) {
        self.extensions.open = true;
        self.extensions.loaded = true;
        if self.extensions.busy() {
            return;
        }
        let repository = Repository::new(&self.app_paths.data);
        self.extensions.manage(ctx, move || {
            repository.inventory().map(ManagementResult::Packages)
        });
    }

    pub(super) fn poll_extensions(&mut self, ctx: &egui::Context) {
        if !self.extensions.loaded {
            self.extensions.loaded = true;
            let repository = Repository::new(&self.app_paths.data);
            if repository.has_installed() {
                self.extensions.manage(ctx, move || {
                    repository.inventory().map(ManagementResult::Packages)
                });
            }
        }
        if self.extensions.inventory.packages.is_empty()
            && self.extensions.operation.is_none()
            && !self.extensions.open
            && !self.extensions.selecting
            && self.extensions.selected.is_none()
            && self.extensions.pending.is_none()
            && self.extensions.running.is_none()
            && self.extensions.picker.is_none()
            && !self.extensions.statistics.has_pending_save()
        {
            return;
        }
        self.extensions.panels.poll(
            ctx,
            &self.app_paths.data,
            &self.extensions.inventory.packages,
        );
        let identity = self
            .tabs
            .get(self.active)
            .filter(|_| !self.home)
            .and_then(|tab| {
                tab.reader
                    .state
                    .document
                    .as_ref()
                    .map(|_| (tab.reader.id, tab.reader.state.content_revision))
            });
        self.extensions.invalidate_document(identity);
        if let Some(receiver) = &self.extensions.operation {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Se interrumpió la operación de paquetes.".into()))
                }
            };
            if let Some(result) = result {
                self.extensions.operation = None;
                self.extensions.operation_label = "";
                match result {
                    Ok(ManagementResult::Packages(packages)) => {
                        self.extensions.inventory = packages;
                        self.extensions.retain_results();
                        self.extensions.message = None;
                    }
                    Ok(ManagementResult::Installed(packages, key)) => {
                        self.extensions.inventory = packages;
                        self.extensions.retain_results();
                        self.extensions.focused = Some(key);
                        self.extensions.preview = None;
                        self.extensions.catalog_preview = None;
                        self.extensions.updates.retain(|p| {
                            self.extensions
                                .focused
                                .as_ref()
                                .is_none_or(|key| p.entry.id != key.0 || p.entry.version != key.1)
                        });
                        self.extensions.show_catalog_tab = false;
                        self.extensions.message =
                            Some("Extensión instalada. Pulsa Activar para usarla.".into());
                    }
                    Ok(ManagementResult::Updates(updates)) => {
                        if updates.is_empty() {
                            self.extensions.message = Some(
                                "No hay actualizaciones compatibles para las extensiones instaladas."
                                    .into(),
                            );
                        }
                        self.extensions.updates = updates;
                    }
                    Ok(ManagementResult::Catalog(package)) => {
                        self.extensions.catalog_preview = Some(package);
                    }
                    Ok(ManagementResult::Preview(path, manifest)) => {
                        self.extensions.catalog_preview = None;
                        self.extensions.preview = Some((path, *manifest))
                    }
                    Err(error) => self.extensions.message = Some(error),
                }
            }
        }
        if let Some(picker) = &mut self.extensions.picker
            && let Some((_, files)) = picker.poll(ctx)
        {
            self.extensions.picker = None;
            if let Some(path) = files.into_iter().next() {
                let repository = Repository::new(&self.app_paths.data);
                self.extensions.operation_label = "Revisando paquete local…";
                self.extensions.manage(ctx, move || {
                    repository
                        .inspect(&path)
                        .map(|manifest| ManagementResult::Preview(path, Box::new(manifest)))
                });
            }
        }
        self.extensions.poll_run();
        let (focus_sessions, notice) = self.extensions.panels.tick_timers(ctx);
        if let Some(notice) = notice {
            self.notice = Some(notice.into());
        }
        let statistics_enabled = self.extensions.inventory.packages.iter().any(|package| {
            package.enabled && package.manifest.panel == Some(HostPanel::ReadingStatistics)
        });
        let current = statistics_enabled
            .then(|| {
                self.state()
                    .document
                    .as_ref()
                    .map(|document| (document.id, document.page, document.info.page_count))
            })
            .flatten();
        let statistics_visible = self.extensions.dock_visible()
            && self.extensions.inventory.packages.iter().any(|package| {
                package.enabled
                    && package.manifest.panel == Some(HostPanel::ReadingStatistics)
                    && self.extensions.panels.active.as_deref()
                        == Some(package.manifest.id.as_str())
            });
        if self.extensions.statistics.sample(
            ctx,
            current,
            ctx.input(|input| input.focused),
            statistics_visible,
            if statistics_enabled {
                focus_sessions
            } else {
                0
            },
            &mut self.preferences.reading_totals,
        ) {
            self.schedule_save();
        }

        if self.extensions.selecting && self.notice.is_none() {
            self.notice = Some(
                "Arrastra un rectángulo sobre la ecuación o el área que quieras enviar. Escape cancela."
                    .into(),
            );
        }
    }

    pub(super) fn capture_for_extension(
        &mut self,
        page: usize,
        bounds: Bounds,
        ctx: &egui::Context,
    ) {
        if self.extensions.pending.is_some() || self.extensions.running.is_some() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if !tab
            .reader
            .state
            .details
            .as_ref()
            .is_some_and(|details| details.can_copy)
        {
            return;
        }
        self.extensions.serial = self.extensions.serial.wrapping_add(1);
        let token = self.extensions.serial;
        let identity = (tab.reader.id, tab.reader.state.content_revision);
        self.extensions.selected = Some((identity, page, bounds));
        self.extensions.capture_error = None;
        self.extensions.capture = None;
        self.extensions.capture_preview = None;
        self.notice = None;
        self.extensions.selecting = false;
        self.extensions.drag = None;
        self.extensions.focus_command = false;
        self.extensions.route_selection();
        self.extensions.open = self.extensions.panels.active.is_none();
        if let Some(worker) = &self.worker {
            match worker.capture(
                tab.reader.id,
                token,
                tab.reader.state.content_revision,
                page,
                bounds,
                tab.reader.state.rotation,
            ) {
                Ok(()) => {
                    self.extensions.pending = Some(token);
                }
                Err(e) => self.extensions.capture_error = Some(e.to_string()),
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn accept_extension_capture(
        &mut self,
        ctx: &egui::Context,
        id: DocumentId,
        token: u64,
        result: Result<SelectionCapture, ReaderError>,
    ) {
        if self.extensions.pending != Some(token)
            || self
                .extensions
                .selected
                .is_none_or(|((requested, _), _, _)| requested != id)
        {
            return;
        }
        self.extensions.pending = None;
        match result {
            Ok(capture) => {
                self.extensions.capture_preview = (!capture.png.is_empty())
                    .then(|| super::snapshot::decode_png_rgba(&capture.png).ok())
                    .flatten()
                    .map(|(width, height, rgba)| {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        ctx.load_texture(
                            format!("ext-capture-preview-{token}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        )
                    });
                self.extensions.capture = Some(capture);
                self.extensions.focus_command = true;
            }
            Err(error) => {
                self.extensions.capture_preview = None;
                self.extensions.capture_error = Some(error.to_string());
            }
        }
    }

    pub(super) fn extension_text_selection(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(selection) = tab
            .reader
            .selection
            .range()
            .and_then(|range| range.single_page())
        else {
            self.notice =
                Some("Selecciona texto en una página o elige un área desde Extensiones.".into());
            return;
        };
        let id = tab.reader.id;
        let Some(content) = self.need_content(id, selection.page) else {
            self.notice = Some("Espera a que termine de cargar el texto.".into());
            return;
        };
        let mut bounds: Option<Bounds> = None;
        for glyph in content
            .glyphs
            .iter()
            .filter(|glyph| selection.contains(glyph.index))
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
        if let Some(bounds) = bounds {
            self.extensions_open(ctx);
            self.capture_for_extension(selection.page, bounds, ctx);
        }
    }

    pub(super) fn extension_page_interaction(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        page: usize,
        rotation: u8,
    ) -> bool {
        if !self.extensions.selecting {
            return false;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let id = self.tabs[self.active].reader.id;
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
        {
            self.extensions.drag = Some((id, page, start));
        }
        if let Some((document, anchor_page, start)) = self.extensions.drag
            && document == id
            && anchor_page == page
            && let Some(end) = ui.input(|i| i.pointer.interact_pos())
        {
            let rect_selection = Rect::from_two_pos(rect.clamp(start), rect.clamp(end));
            super::snapshot::paint_crop_overlay(ui, rect, Some(rect_selection));
            if ui.input(|i| i.pointer.primary_released()) {
                if rect_selection.width() >= 4.0 && rect_selection.height() >= 4.0 {
                    let bounds =
                        super::snapshot::normalized_crop_bounds(rect, rect_selection, rotation);
                    self.capture_for_extension(page, bounds, ui.ctx());
                } else {
                    self.extensions.drag = None;
                }
            }
        } else {
            super::snapshot::paint_crop_overlay(ui, rect, None);
            if self.extensions.drag.is_some() && ui.input(|i| i.pointer.primary_released()) {
                self.extensions.drag = None;
            }
        }
        true
    }
}
