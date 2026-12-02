//! Optional PDF page tools. PDFium processing remains on the document worker.
use super::ReaderApp;
use crate::desktop::dialogs::PendingDialog;
use crabpdf_core::document::{DocumentId, ErrorKind, ReaderError};
use crabpdf_runtime::pdfium::organize::{
    MAX_ATTACHMENTS, MAX_PAGES, OrganizeMode, OrganizeRequest,
};
use eframe::egui;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    time::Duration,
};

enum Picker {
    Attach(PendingDialog),
    Save(PendingDialog),
}

struct Job {
    cancelled: Arc<AtomicBool>,
    receive: Receiver<Result<Vec<PathBuf>, ReaderError>>,
}

#[derive(Default)]
pub(super) struct PdfOrganizer {
    document: Option<DocumentId>,
    mode: OrganizeMode,
    ranges: String,
    manual_ranges: bool,
    selected: BTreeSet<usize>,
    order: Vec<usize>,
    attachments: Vec<PathBuf>,
    rotation: u8,
    picker: Option<Picker>,
    job: Option<Job>,
    message: Option<String>,
    details: Option<String>,
    created: Vec<PathBuf>,
}

fn label(mode: OrganizeMode) -> &'static str {
    match mode {
        OrganizeMode::Extract => "Extraer páginas",
        OrganizeMode::Remove => "Quitar páginas",
        OrganizeMode::Reorder => "Reordenar páginas",
        OrganizeMode::Split => "Dividir por rangos",
        OrganizeMode::Merge => "Combinar PDF",
    }
}

impl PdfOrganizer {
    fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        match job.receive.try_recv() {
            Ok(Ok(paths)) => {
                let count = paths.len();
                self.created = paths;
                self.message = Some(if count == 1 {
                    "La copia se guardó.".into()
                } else {
                    format!("Se guardaron {count} archivos.")
                });
            }
            Ok(Err(error)) => {
                self.message = Some(error.to_string());
                self.details = error.details;
            }
            Err(TryRecvError::Disconnected) => {
                self.message = Some("Se interrumpió la exportación.".into());
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        }
        self.job = None;
    }

    fn visual(&self) -> bool {
        !self.manual_ranges
            && matches!(
                self.mode,
                OrganizeMode::Extract | OrganizeMode::Remove | OrganizeMode::Reorder
            )
    }

    fn page_list(&mut self, ui: &mut egui::Ui, pages: usize) {
        let reorder = self.mode == OrganizeMode::Reorder;
        if reorder && self.order.len() != pages {
            self.order = (1..=pages).collect();
        }
        if reorder {
            if ui.button("Restaurar orden").clicked() {
                self.order = (1..=pages).collect();
            }
        } else {
            ui.horizontal(|ui| {
                if ui.button("Seleccionar todas").clicked() {
                    self.selected = (1..=pages).collect();
                }
                if ui.button("Limpiar selección").clicked() {
                    self.selected.clear();
                }
                ui.label(format!("{} seleccionadas", self.selected.len()));
            });
        }
        let mut swap = None;
        let row_height = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical()
            .id_salt("organizer-page-list")
            .max_height(170.0)
            .show_rows(ui, row_height, pages, |ui, visible| {
                for index in visible {
                    if reorder {
                        ui.horizontal(|ui| {
                            let page = self.order[index];
                            ui.label(format!("Página {page}"));
                            if ui
                                .add_enabled(index > 0, egui::Button::new("Subir"))
                                .clicked()
                            {
                                swap = Some((index, index - 1));
                            }
                            if ui
                                .add_enabled(index + 1 < pages, egui::Button::new("Bajar"))
                                .clicked()
                            {
                                swap = Some((index, index + 1));
                            }
                        });
                    } else {
                        let page = index + 1;
                        let mut selected = self.selected.contains(&page);
                        if ui
                            .checkbox(&mut selected, format!("Página {page}"))
                            .changed()
                        {
                            if selected {
                                self.selected.insert(page);
                            } else {
                                self.selected.remove(&page);
                            }
                        }
                    }
                }
            });
        if let Some((from, to)) = swap {
            self.order.swap(from, to);
        }
    }

    fn form(&mut self, ui: &mut egui::Ui, id: DocumentId, name: &str, pages: usize) {
        ui.heading(name);
        ui.label(format!("{pages} páginas"));
        if pages > MAX_PAGES {
            ui.label("Organizar PDF admite documentos de hasta 50 000 páginas.");
            return;
        }
        egui::ComboBox::from_label("Operación")
            .selected_text(label(self.mode))
            .show_ui(ui, |ui| {
                for mode in [
                    OrganizeMode::Extract,
                    OrganizeMode::Remove,
                    OrganizeMode::Reorder,
                    OrganizeMode::Split,
                    OrganizeMode::Merge,
                ] {
                    if ui
                        .selectable_value(&mut self.mode, mode, label(mode))
                        .changed()
                    {
                        self.ranges.clear();
                        self.selected.clear();
                        self.order.clear();
                        self.message = None;
                        self.details = None;
                        self.created.clear();
                    }
                }
            });

        if matches!(
            self.mode,
            OrganizeMode::Extract | OrganizeMode::Remove | OrganizeMode::Reorder
        ) {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.manual_ranges, false, "Por páginas");
                ui.selectable_value(&mut self.manual_ranges, true, "Por rangos");
            });
        }
        if self.mode == OrganizeMode::Merge {
            ui.label("El PDF abierto ocupa el primer lugar de la combinación.");
            if ui
                .add_enabled(
                    self.attachments.len() < MAX_ATTACHMENTS,
                    egui::Button::new("Agregar PDF…"),
                )
                .clicked()
            {
                self.picker = Some(Picker::Attach(PendingDialog::pdf_attachments(id)));
            }
            let mut swap = None;
            let mut remove = None;
            let len = self.attachments.len();
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .show(ui, |ui| {
                    for (i, file) in self.attachments.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(file.file_name().unwrap_or_default().to_string_lossy())
                                .on_hover_text(file.display().to_string());
                            if ui.add_enabled(i > 0, egui::Button::new("Subir")).clicked() {
                                swap = Some((i, i - 1));
                            }
                            if ui
                                .add_enabled(i + 1 < len, egui::Button::new("Bajar"))
                                .clicked()
                            {
                                swap = Some((i, i + 1));
                            }
                            if ui.button("Quitar").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            if let Some((i, j)) = swap {
                self.attachments.swap(i, j);
            }
            if let Some(i) = remove {
                self.attachments.remove(i);
            }
        } else if self.visual() {
            self.page_list(ui, pages);
        } else {
            let (prompt, hint) = match self.mode {
                OrganizeMode::Extract => ("Páginas que quieres extraer", "Ejemplo: 1,3-5"),
                OrganizeMode::Remove => ("Páginas que quieres quitar", "Ejemplo: 2,5-7"),
                OrganizeMode::Reorder => {
                    ("Páginas en el nuevo orden", "Incluye cada página una vez.")
                }
                OrganizeMode::Split => ("Un grupo por archivo", "Ejemplo: 1-3;4-6;7"),
                OrganizeMode::Merge => unreachable!("merge has its own form"),
            };
            ui.label(prompt);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.ranges)
                        .desired_width(240.0)
                        .char_limit(4096),
                );
                if self.mode != OrganizeMode::Split
                    && self.mode != OrganizeMode::Remove
                    && ui.button("Todas").clicked()
                {
                    self.ranges = format!("1-{pages}");
                }
            });
            ui.small(hint);
        }
        egui::ComboBox::from_label("Giro de las páginas exportadas")
            .selected_text(format!("{}°", u16::from(self.rotation) * 90))
            .show_ui(ui, |ui| {
                for turns in 0..4_u8 {
                    ui.selectable_value(
                        &mut self.rotation,
                        turns,
                        format!("{}°", u16::from(turns) * 90),
                    );
                }
            });

        ui.separator();
        ui.small("Los marcadores del documento pueden quedar fuera de la copia.");
        if self.mode == OrganizeMode::Split {
            ui.small("Cada grupo se guarda con el sufijo -001.pdf, -002.pdf, etc.");
        }
        let ready = if self.mode == OrganizeMode::Merge {
            !self.attachments.is_empty()
        } else if self.visual() {
            match self.mode {
                OrganizeMode::Reorder => !self.order.is_empty(),
                OrganizeMode::Remove => !self.selected.is_empty() && self.selected.len() < pages,
                _ => !self.selected.is_empty(),
            }
        } else {
            !self.ranges.trim().is_empty()
        };
        if ui
            .add_enabled(
                ready && self.picker.is_none(),
                egui::Button::new("Exportar PDF nuevo…"),
            )
            .clicked()
        {
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            self.picker = Some(Picker::Save(PendingDialog::organized_pdf(
                id,
                format!("{stem} - páginas.pdf"),
            )));
        }
    }
}

impl ReaderApp {
    pub(super) fn show_pdf_organizer(&mut self, parent: &mut egui::Ui, visible: bool) {
        if !visible && self.pdf_organizer.job.is_none() && self.pdf_organizer.picker.is_none() {
            return;
        }
        let ctx = parent.ctx().clone();
        let active = self.state().document.as_ref().map(|document| {
            let info = &document.info;
            let pdf = info
                .path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
            (document.id, info.file_name(), info.page_count, pdf)
        });
        let state = &mut self.pdf_organizer;
        state.poll_job(&ctx);
        let picked = state.picker.as_mut().and_then(|picker| {
            let (dialog, save) = match picker {
                Picker::Attach(dialog) => (dialog, false),
                Picker::Save(dialog) => (dialog, true),
            };
            dialog.poll(&ctx).map(|data| (save, data))
        });

        if let Some((save, (id, paths))) = picked {
            state.picker = None;
            if active
                .as_ref()
                .is_some_and(|(active_id, _, _, _)| Some(*active_id) == id)
            {
                if save {
                    if let Some(mut output) = paths.into_iter().next() {
                        if output.extension().is_none() {
                            output.set_extension("pdf");
                        }
                        let cancelled = Arc::new(AtomicBool::new(false));
                        let request = OrganizeRequest {
                            output,
                            ranges: state.ranges.clone(),
                            explicit_pages: state.visual().then(|| {
                                if state.mode == OrganizeMode::Reorder {
                                    state.order.clone()
                                } else {
                                    state.selected.iter().copied().collect()
                                }
                            }),
                            mode: state.mode,
                            attachments: if state.mode == OrganizeMode::Merge {
                                state.attachments.clone()
                            } else {
                                Vec::new()
                            },
                            rotation: state.rotation,
                            cancelled: Arc::clone(&cancelled),
                        };
                        let result = self
                            .worker
                            .as_ref()
                            .ok_or_else(|| {
                                ReaderError::new(ErrorKind::Worker, "El motor no está disponible.")
                            })
                            .and_then(|worker| {
                                worker.organize_pdf(
                                    id.expect("the picker has a bound document"),
                                    request,
                                )
                            });
                        state.message = None;
                        state.details = None;
                        state.created.clear();
                        match result {
                            Ok(receive) => {
                                state.job = Some(Job { cancelled, receive });
                                ctx.request_repaint_after(Duration::from_millis(100));
                            }
                            Err(error) => state.message = Some(error.to_string()),
                        }
                    }
                } else {
                    for path in paths {
                        if state.attachments.len() == MAX_ATTACHMENTS {
                            state.message = Some(format!(
                                "Se pueden agregar hasta {MAX_ATTACHMENTS} PDF por operación."
                            ));
                            break;
                        }
                        if path
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
                        {
                            state.attachments.push(path);
                        }
                    }
                }
            }
        }

        if !visible {
            return;
        }
        let mut open_copy = None;
        self.extensions
            .office_dock(parent, &self.app_paths.data, |ui| {
                if let Some(job) = &state.job {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Preparando los archivos…");
                        if ui
                            .add_enabled(
                                !job.cancelled.load(Ordering::Relaxed),
                                egui::Button::new("Cancelar"),
                            )
                            .clicked()
                        {
                            job.cancelled.store(true, Ordering::Relaxed);
                        }
                    });
                    return;
                }

                if let Some(message) = &state.message {
                    ui.label(message);
                }
                if let Some(details) = &state.details {
                    ui.collapsing("Detalles", |ui| {
                        ui.label(details);
                    });
                }
                if let Some(first) = state.created.first()
                    && ui
                        .button(if state.created.len() == 1 {
                            "Abrir copia"
                        } else {
                            "Abrir primera parte"
                        })
                        .clicked()
                {
                    open_copy = Some(first.clone());
                }
                match &active {
                    Some((id, name, pages, true)) => {
                        if state.document != Some(*id) && state.picker.is_none() {
                            state.ranges.clear();
                            state.selected.clear();
                            state.order.clear();
                            state.attachments.clear();
                            state.document = Some(*id);
                        }
                        ui.add_enabled_ui(state.picker.is_none(), |ui| {
                            state.form(ui, *id, name, *pages)
                        });
                    }
                    _ => {
                        ui.label("Abre un PDF para organizar sus páginas.");
                    }
                }
            });
        if let Some(path) = open_copy {
            self.open_path(path);
        }
    }
}
