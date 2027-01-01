//! Optional PDF page tools. PDFium processing remains on the document worker.
use super::ReaderApp;
use super::extensions::{card, palette, pill, primary};
use crate::desktop::dialogs::PendingDialog;
use crabpdf_core::document::{DocumentId, ErrorKind, ReaderError};
use crabpdf_runtime::pdfium::organize::{
    MAX_ATTACHMENTS, MAX_PAGES, OrganizeMode, OrganizeRequest,
};
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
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

const MODES: &[(OrganizeMode, &str, &str)] = &[
    (
        OrganizeMode::Extract,
        "Extraer",
        "Crea un nuevo PDF únicamente con las páginas elegidas.",
    ),
    (
        OrganizeMode::Remove,
        "Quitar",
        "Exporta una copia excluyendo las páginas seleccionadas.",
    ),
    (
        OrganizeMode::Reorder,
        "Reordenar",
        "Cambia el orden de las páginas en una copia nueva.",
    ),
    (
        OrganizeMode::Split,
        "Dividir",
        "Separa el documento en varios archivos por grupos de páginas.",
    ),
    (
        OrganizeMode::Merge,
        "Combinar",
        "Une este PDF con otros archivos en un único documento.",
    ),
];

fn mode_description(mode: OrganizeMode) -> &'static str {
    MODES
        .iter()
        .find(|(m, _, _)| *m == mode)
        .map_or("", |(_, _, desc)| *desc)
}

impl PdfOrganizer {
    fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        match job.receive.try_recv() {
            Ok(Ok(paths)) => {
                let count = paths.len();
                self.created = paths;
                self.message = Some(if count == 1 {
                    "La copia se guardó correctamente.".into()
                } else {
                    format!("Se guardaron {count} archivos correctamente.")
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
        let colors = palette(ui);
        let reorder = self.mode == OrganizeMode::Reorder;
        if reorder && self.order.len() != pages {
            self.order = (1..=pages).collect();
        }
        if reorder {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Invertir orden").clicked() {
                    self.order.reverse();
                }
                if ui.small_button("Restaurar").clicked() {
                    self.order = (1..=pages).collect();
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Selección rápida")
                        .small()
                        .color(colors.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pill(
                        ui,
                        &format!("{} / {pages}", self.selected.len()),
                        colors.accent,
                    );
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Todas").clicked() {
                    self.selected = (1..=pages).collect();
                }
                if ui.small_button("Impares").clicked() {
                    self.selected = (1..=pages).filter(|p| p % 2 == 1).collect();
                }
                if ui.small_button("Pares").clicked() {
                    self.selected = (1..=pages).filter(|p| p % 2 == 0).collect();
                }
                if pages >= 2 && ui.small_button("1.ª mitad").clicked() {
                    self.selected = (1..=pages.div_ceil(2)).collect();
                }
                if pages >= 2 && ui.small_button("2.ª mitad").clicked() {
                    self.selected = ((pages.div_ceil(2) + 1)..=pages).collect();
                }
                if ui.small_button("Invertir").clicked() {
                    let next: BTreeSet<usize> =
                        (1..=pages).filter(|p| !self.selected.contains(p)).collect();
                    self.selected = next;
                }
                if ui
                    .add_enabled(
                        !self.selected.is_empty(),
                        egui::Button::new(RichText::new("Limpiar").small()),
                    )
                    .clicked()
                {
                    self.selected.clear();
                }
            });
        }
        ui.add_space(4.0);
        let mut swap = None;
        let row_height = ui.spacing().interact_size.y + 2.0;
        egui::ScrollArea::vertical()
            .id_salt("organizer-page-list")
            .max_height(186.0)
            .show_rows(ui, row_height, pages, |ui, visible| {
                for index in visible {
                    if reorder {
                        ui.horizontal(|ui| {
                            let page = self.order[index];
                            ui.label(
                                RichText::new(format!("#{}", index + 1))
                                    .small()
                                    .monospace()
                                    .color(colors.muted),
                            );
                            ui.label(format!("Página {page}"));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            index + 1 < pages,
                                            egui::Button::new("▼").small(),
                                        )
                                        .on_hover_text("Mover hacia abajo")
                                        .clicked()
                                    {
                                        swap = Some((index, index + 1));
                                    }
                                    if ui
                                        .add_enabled(index > 0, egui::Button::new("▲").small())
                                        .on_hover_text("Mover hacia arriba")
                                        .clicked()
                                    {
                                        swap = Some((index, index - 1));
                                    }
                                },
                            );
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
        let colors = palette(ui);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pill(ui, &format!("{pages} pág."), colors.muted);
                });
            });
            if pages > MAX_PAGES {
                ui.label("Organizar PDF admite documentos de hasta 50 000 páginas.");
                return;
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Operación").small().color(colors.muted));
            ui.horizontal_wrapped(|ui| {
                for &(mode, short, _) in MODES {
                    if ui.selectable_value(&mut self.mode, mode, short).changed() {
                        self.ranges.clear();
                        self.selected.clear();
                        self.order.clear();
                        self.message = None;
                        self.details = None;
                        self.created.clear();
                    }
                }
            });
            ui.label(
                RichText::new(mode_description(self.mode))
                    .small()
                    .color(colors.muted),
            );
        });
        if pages > MAX_PAGES {
            return;
        }

        ui.add_space(6.0);
        card(ui, |ui| {
            if matches!(
                self.mode,
                OrganizeMode::Extract | OrganizeMode::Remove | OrganizeMode::Reorder
            ) {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.manual_ranges, false, "Lista de páginas");
                    ui.selectable_value(&mut self.manual_ranges, true, "Rangos de texto");
                });
                ui.add_space(4.0);
            }
            if self.mode == OrganizeMode::Merge {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Documentos a unir").small().strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        pill(
                            ui,
                            &format!("{} + {}", 1, self.attachments.len()),
                            colors.accent,
                        );
                    });
                });
                ui.label(
                    RichText::new("El PDF abierto siempre va primero.")
                        .small()
                        .color(colors.muted),
                );
                ui.add_space(4.0);
                if primary(
                    ui,
                    self.attachments.len() < MAX_ATTACHMENTS,
                    "+ Agregar PDF…",
                )
                .clicked()
                {
                    self.picker = Some(Picker::Attach(PendingDialog::pdf_attachments(id)));
                }
                let mut swap = None;
                let mut remove = None;
                let len = self.attachments.len();
                if len > 0 {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("organizer-merge-list")
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for (i, file) in self.attachments.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("#{}", i + 2))
                                            .small()
                                            .monospace()
                                            .color(colors.muted),
                                    );
                                    ui.label(
                                        file.file_name().unwrap_or_default().to_string_lossy(),
                                    )
                                    .on_hover_text(file.display().to_string());
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("×")
                                                .on_hover_text("Quitar de la lista")
                                                .clicked()
                                            {
                                                remove = Some(i);
                                            }
                                            if ui
                                                .add_enabled(
                                                    i + 1 < len,
                                                    egui::Button::new("▼").small(),
                                                )
                                                .clicked()
                                            {
                                                swap = Some((i, i + 1));
                                            }
                                            if ui
                                                .add_enabled(i > 0, egui::Button::new("▲").small())
                                                .clicked()
                                            {
                                                swap = Some((i, i - 1));
                                            }
                                        },
                                    );
                                });
                            }
                        });
                }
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
                    OrganizeMode::Extract => ("Páginas a extraer", "Ejemplo: 1,3-5"),
                    OrganizeMode::Remove => ("Páginas a quitar", "Ejemplo: 2,5-7"),
                    OrganizeMode::Reorder => {
                        ("Nuevo orden de páginas", "Incluye cada página una vez.")
                    }
                    OrganizeMode::Split => ("Grupos separados por ;", "Ejemplo: 1-3;4-6;7"),
                    OrganizeMode::Merge => unreachable!("merge has its own form"),
                };
                ui.label(RichText::new(prompt).small().strong());
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ranges)
                            .desired_width((ui.available_width() - 62.0).max(120.0))
                            .char_limit(4096)
                            .hint_text(hint),
                    );
                    if self.mode != OrganizeMode::Split
                        && self.mode != OrganizeMode::Remove
                        && ui.small_button("Todas").clicked()
                    {
                        self.ranges = format!("1-{pages}");
                    }
                });
                ui.label(RichText::new(hint).small().color(colors.muted));
            }
        });

        ui.add_space(6.0);
        card(ui, |ui| {
            ui.label(
                RichText::new("Rotación de páginas exportadas")
                    .small()
                    .color(colors.muted),
            );
            ui.horizontal_wrapped(|ui| {
                for turns in 0..4_u8 {
                    let deg = u16::from(turns) * 90;
                    ui.selectable_value(&mut self.rotation, turns, format!("{deg}°"));
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("El documento original nunca se modifica. Los marcadores pueden quedar fuera de la copia.")
                    .small()
                    .color(colors.muted),
            );
            if self.mode == OrganizeMode::Split {
                ui.label(
                    RichText::new("Cada grupo se guarda con sufijo -001.pdf, -002.pdf, etc.")
                        .small()
                        .color(colors.muted),
                );
            }
            ui.add_space(4.0);
            let ready = if self.mode == OrganizeMode::Merge {
                !self.attachments.is_empty()
            } else if self.visual() {
                match self.mode {
                    OrganizeMode::Reorder => !self.order.is_empty(),
                    OrganizeMode::Remove => {
                        !self.selected.is_empty() && self.selected.len() < pages
                    }
                    _ => !self.selected.is_empty(),
                }
            } else {
                !self.ranges.trim().is_empty()
            };
            if primary(ui, ready && self.picker.is_none(), "Exportar PDF nuevo…").clicked() {
                let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
                self.picker = Some(Picker::Save(PendingDialog::organized_pdf(
                    id,
                    format!("{stem} - páginas.pdf"),
                )));
            }
        });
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
        state.poll_job();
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
        let mut reveal_copy = None;
        self.extensions
            .office_dock(parent, &self.app_paths.data, |ui| {
                if let Some(job) = &state.job {
                    card(ui, |ui| {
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
                    });
                    return;
                }

                if state.message.is_some() || !state.created.is_empty() {
                    card(ui, |ui| {
                        if let Some(message) = &state.message {
                            let color = if state.created.is_empty() {
                                ui.visuals().error_fg_color
                            } else {
                                Color32::from_rgb(64, 174, 114)
                            };
                            ui.label(RichText::new(message).strong().color(color));
                        }
                        if let Some(details) = &state.details {
                            ui.collapsing("Detalles", |ui| {
                                ui.label(details);
                            });
                        }
                        if let Some(first) = state.created.first() {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let label = if state.created.len() == 1 {
                                    "Abrir copia"
                                } else {
                                    "Abrir primera parte"
                                };
                                if primary(ui, true, label).clicked() {
                                    open_copy = Some(first.clone());
                                }
                                if ui.button("Mostrar en carpeta").clicked() {
                                    reveal_copy = Some(first.clone());
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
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
                        card(ui, |ui| {
                            ui.label("Abre un archivo PDF para organizar sus páginas.");
                        });
                    }
                }
            });
        if let Some(path) = open_copy {
            self.open_path(path);
        }
        if let Some(path) = reveal_copy {
            let _ = crate::desktop::shell::reveal(&path);
        }
    }
}
