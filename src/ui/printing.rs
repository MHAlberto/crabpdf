//! Print setup and asynchronous spooler submission.
use super::*;
use crate::desktop::printing::{self, Scale, TemporaryPdf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};

struct PrintJob {
    document: DocumentId,
    file: TemporaryPdf,
    cancelled: Arc<AtomicBool>,
    printer: String,
    scale: Scale,
}

enum Job {
    Preparing(PrintJob),
    Submitting {
        cancelled: Arc<AtomicBool>,
        receive: mpsc::Receiver<std::io::Result<bool>>,
    },
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PageChoice {
    #[default]
    All,
    Current,
    Custom,
}

impl PageChoice {
    fn range(self, current: usize, total: usize, custom: &str) -> Result<String, &'static str> {
        use crabpdf_application::printing::pages;

        match self {
            Self::All => pages("", total),
            Self::Current => pages(&current.to_string(), total),
            Self::Custom if custom.trim().is_empty() => Err("Indica un rango de páginas."),
            Self::Custom => pages(custom, total),
        }
    }
}

fn count_normalized_pages(range: &str) -> usize {
    range
        .split(',')
        .filter_map(|part| match part.split_once('-') {
            Some((first, last)) => {
                let length = last
                    .parse::<usize>()
                    .ok()?
                    .checked_sub(first.parse::<usize>().ok()?)?;
                length.checked_add(1)
            }
            None => part.parse::<usize>().ok().map(|_| 1),
        })
        .sum()
}

#[derive(Default)]
pub(super) struct PrintDialog {
    pub(super) open: bool,
    document: Option<DocumentId>,
    choice: PageChoice,
    range: String,
    fit: bool,
    printer: String,
    available: Vec<String>,
    discovery: Option<mpsc::Receiver<std::io::Result<Vec<String>>>>,
    discovery_error: Option<String>,
    printers_loaded: bool,
    job: Option<Job>,
    message: Option<String>,
}

impl PrintDialog {
    fn discover(&mut self, ctx: &egui::Context) {
        if self.discovery.is_some() {
            return;
        }
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        self.discovery_error = None;
        match std::thread::Builder::new()
            .name("crabpdf-printers".into())
            .spawn(move || {
                let _ = send.send(printing::printers());
                repaint.request_repaint();
            }) {
            Ok(_) => self.discovery = Some(receive),
            Err(error) => self.discovery_error = Some(error.to_string()),
        }
    }

    pub(super) fn prepared(
        &mut self,
        ctx: &egui::Context,
        document: DocumentId,
        result: Result<(), ReaderError>,
    ) {
        if !matches!(&self.job, Some(Job::Preparing(job)) if job.document == document) {
            return;
        }
        let Some(Job::Preparing(job)) = self.job.take() else {
            return;
        };
        if job.cancelled.load(Ordering::Relaxed) {
            self.message = Some("Impresión cancelada.".into());
            return;
        }
        if let Err(error) = result {
            self.message = Some(error.to_string());
            return;
        }
        let (send, receive) = mpsc::channel();
        let cancelled = Arc::clone(&job.cancelled);
        let repaint = ctx.clone();
        match std::thread::Builder::new()
            .name("crabpdf-print-submit".into())
            .spawn(move || {
                let result =
                    printing::submit(&job.file.path, &job.printer, job.scale, &job.cancelled);
                let _ = send.send(result);
                repaint.request_repaint();
            }) {
            Ok(_) => self.job = Some(Job::Submitting { cancelled, receive }),
            Err(error) => self.message = Some(error.to_string()),
        }
    }

    fn poll(&mut self) {
        if let Some(receive) = &self.discovery {
            match receive.try_recv() {
                Ok(Ok(mut printers)) => {
                    printers.sort_unstable();
                    printers.dedup();
                    self.available = printers;
                    self.printers_loaded = true;
                    self.discovery = None;
                }
                Ok(Err(error)) => {
                    self.discovery_error = Some(error.to_string());
                    self.discovery = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.discovery = None;
                    self.discovery_error = Some("Se interrumpió la búsqueda de impresoras.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(Job::Submitting { receive, .. }) = &self.job {
            let status = match receive.try_recv() {
                Ok(Ok(true)) => "Trabajo enviado a la cola del sistema.".to_owned(),
                Ok(Ok(false)) => "Impresión cancelada.".to_owned(),
                Ok(Err(error)) => error.to_string(),
                Err(mpsc::TryRecvError::Disconnected) => {
                    "Se interrumpió el envío a la impresora.".into()
                }
                Err(mpsc::TryRecvError::Empty) => return,
            };
            self.job = None;
            self.message = Some(status);
        }
    }

    fn printer_options(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label(egui::RichText::new("Destino").strong());
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("print-printer")
                .selected_text(self.printer_name())
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.printer,
                        String::new(),
                        "Predeterminada del sistema",
                    );
                    for printer in &self.available {
                        ui.selectable_value(&mut self.printer, printer.clone(), printer);
                    }
                });
            if ui
                .add_enabled(
                    self.discovery.is_none(),
                    egui::Button::new("Actualizar lista"),
                )
                .clicked()
            {
                self.discover(ui.ctx());
            }
        });
        if self.discovery.is_some() {
            ui.weak("Buscando impresoras…");
        } else if let Some(error) = &self.discovery_error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        let unavailable = self.printers_loaded
            && !self.printer.is_empty()
            && !self.available.contains(&self.printer);
        if unavailable {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Elige otra impresora. La seleccionada ya no aparece en el sistema.",
            );
        }
        !unavailable
    }

    fn printer_name(&self) -> &str {
        if self.printer.is_empty() {
            "Predeterminada del sistema"
        } else {
            &self.printer
        }
    }
}

impl ReaderApp {
    pub(super) fn open_print(&mut self, ctx: &egui::Context) {
        self.printing.open = true;
        if self.printing.job.is_none() {
            self.printing.discover(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn show_printing(&mut self, ctx: &egui::Context) {
        let active = self.state().document.as_ref();
        let title = if self.printing.open {
            active.map(|doc| doc.info.file_name()).unwrap_or_default()
        } else {
            String::new()
        };
        let active = active.map(|doc| (doc.id, doc.page + 1, doc.info.page_count));
        let dialog = &mut self.printing;
        dialog.poll();
        if matches!(&dialog.job, Some(Job::Preparing(job)) if self.worker.is_none() || !self.tabs.iter().any(|tab| tab.reader.id == job.document))
        {
            dialog.job = None;
            dialog.message = Some("El documento se cerró antes de preparar el trabajo.".into());
        }
        if !dialog.open {
            return;
        }
        if dialog.document != active.map(|(id, _, _)| id) {
            dialog.document = active.map(|(id, _, _)| id);
            dialog.choice = PageChoice::All;
            dialog.range.clear();
        }
        let mut open = true;
        let mut close = false;
        let mut start = None;
        egui::Window::new("Imprimir PDF")
            .open(&mut open)
            .default_width(470.0)
            .collapsible(false)
            .show(ctx, |ui| {
                if let Some(job) = &dialog.job {
                    let (status, cancel) = match job {
                        Job::Preparing(job) => ("Preparando las páginas…", &job.cancelled),
                        Job::Submitting { cancelled, .. } => {
                            ("Enviando a la impresora…", cancelled)
                        }
                    };
                    let cancelling = cancel.load(Ordering::Relaxed);
                    ui.label(if cancelling {
                        "Cancelando el trabajo…"
                    } else {
                        status
                    });
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(!cancelling, egui::Button::new("Cancelar trabajo"))
                        .clicked()
                    {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    return;
                }
                let Some((document, page, total)) = active else {
                    ui.label("Abre un documento para imprimir.");
                    return;
                };
                let printer_ready = dialog.printer_options(ui);
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Páginas").strong());
                let mut focus_range = false;
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut dialog.choice, PageChoice::All, "Todas");
                    ui.selectable_value(
                        &mut dialog.choice,
                        PageChoice::Current,
                        format!("Actual ({page})"),
                    );
                    focus_range = ui
                        .selectable_value(&mut dialog.choice, PageChoice::Custom, "Personalizar")
                        .changed();
                });
                if dialog.choice == PageChoice::Custom {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut dialog.range)
                            .hint_text("Páginas, p. ej. 2,4-7")
                            .char_limit(256),
                    );
                    if focus_range {
                        field.request_focus();
                    }
                }
                let range = dialog.choice.range(page, total, &dialog.range);
                if dialog.choice == PageChoice::Custom
                    && let Err(error) = &range
                {
                    ui.colored_label(ui.visuals().warn_fg_color, *error);
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Escala").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut dialog.fit, false, "Tamaño real");
                    ui.selectable_value(&mut dialog.fit, true, "Ajustar al área imprimible");
                });
                ui.add_space(12.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(egui::RichText::new(&title).strong()).truncate())
                        .on_hover_text(&title);
                    if let Ok(range) = &range {
                        let selected = count_normalized_pages(range);
                        if selected == 1 {
                            ui.label(format!("1 página de {total}"));
                        } else {
                            ui.label(format!("{selected} de {total} páginas"));
                        }
                        ui.add(egui::Label::new(egui::RichText::new(range).weak()).truncate())
                            .on_hover_text(range);
                    } else if dialog.choice != PageChoice::Custom
                        && let Err(error) = &range
                    {
                        ui.colored_label(ui.visuals().warn_fg_color, *error);
                    }
                });
                ui.add_space(10.0);
                if let Some(message) = &dialog.message {
                    ui.label(message);
                    ui.add_space(6.0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let accent = theme::palette(if ui.visuals().dark_mode {
                        Theme::Dark
                    } else {
                        Theme::Light
                    })
                    .accent;
                    let print =
                        egui::Button::new(egui::RichText::new("Imprimir").strong().color(accent))
                            .fill(accent.gamma_multiply(0.10))
                            .stroke(egui::Stroke::new(1.0, accent));
                    if ui
                        .add_enabled(printer_ready && range.is_ok(), print)
                        .clicked()
                        && let Ok(range) = range
                    {
                        start = Some((document, range));
                    }
                    close = ui.button("Cerrar").clicked();
                });
            });
        dialog.open = open && !close;
        if let Some((document, range)) = start {
            let job = TemporaryPdf::create(&self.app_paths.data)
                .map_err(|e| e.to_string())
                .and_then(|file| {
                    self.worker
                        .as_ref()
                        .ok_or_else(|| "El lector no está disponible.".to_owned())?
                        .prepare_print(document, file.path.clone(), range)
                        .map_err(|e| e.to_string())?;
                    Ok(PrintJob {
                        document,
                        file,
                        cancelled: Arc::new(AtomicBool::new(false)),
                        printer: dialog.printer.clone(),
                        scale: if dialog.fit {
                            Scale::Fit
                        } else {
                            Scale::Actual
                        },
                    })
                });
            match job {
                Ok(job) => {
                    dialog.message = None;
                    dialog.job = Some(Job::Preparing(job));
                }
                Err(error) => dialog.message = Some(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PageChoice, count_normalized_pages};

    #[test]
    fn print_summary_counts_merged_ranges_and_requires_custom_input() {
        assert_eq!(PageChoice::All.range(4, 10, "9").unwrap(), "1-10");
        assert_eq!(PageChoice::Current.range(4, 10, "9").unwrap(), "4");
        assert!(PageChoice::Custom.range(4, 10, " ").is_err());
        assert!(PageChoice::Custom.range(4, 10, "3,11").is_err());
        let custom = PageChoice::Custom.range(4, 10, "2,6-8,4-6").unwrap();
        assert_eq!(custom, "2,4-8");
        assert_eq!(count_normalized_pages(&custom), 6);
    }
}
