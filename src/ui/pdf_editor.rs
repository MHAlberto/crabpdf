use super::extensions::{card, palette, pill, primary};
use super::*;
use crate::desktop::dialogs::PendingDialog;
use crabpdf_application::formats::Format;
use crabpdf_runtime::pdfium::editing::{EditPdfRequest, PdfEdit};
use eframe::egui::{Color32, RichText};
use std::sync::mpsc::{Receiver, TryRecvError};

const WATERMARK_PRESETS: &[&str] = &["CONFIDENCIAL", "BORRADOR", "COPIA", "SOLO LECTURA"];

const ALIGN_GRID: [[(&str, [u8; 2]); 3]; 3] = [
    [("↖", [12, 10]), ("↑", [50, 10]), ("↗", [88, 10])],
    [("←", [12, 50]), ("•", [50, 50]), ("→", [88, 50])],
    [("↙", [12, 90]), ("↓", [50, 90]), ("↘", [88, 90])],
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Signature,
    Typed,
    Text,
    Image,
    Numbers,
    Watermark,
}

impl Tool {
    const ITEMS: [(Self, &str); 6] = [
        (Self::Signature, "Dibujar firma"),
        (Self::Typed, "Escribir firma"),
        (Self::Text, "Texto"),
        (Self::Image, "Imagen"),
        (Self::Numbers, "Numeración"),
        (Self::Watermark, "Marca de agua"),
    ];

    fn uses_width(self) -> bool {
        matches!(self, Self::Signature | Self::Image)
    }

    fn all_pages(self) -> bool {
        matches!(self, Self::Numbers | Self::Watermark)
    }
}

enum Picker {
    Image(PendingDialog),
    Save {
        dialog: PendingDialog,
        operation: PdfEdit,
        page: usize,
        position: [f32; 2],
        size: f32,
    },
}

impl Picker {
    fn dialog(&mut self) -> &mut PendingDialog {
        match self {
            Self::Image(dialog) | Self::Save { dialog, .. } => dialog,
        }
    }
}

#[derive(Default)]
pub(super) struct PdfEditor {
    document: Option<DocumentId>,
    source: Option<PathBuf>,
    page: usize,
    tool: Tool,
    text: String,
    image: Option<PathBuf>,
    strokes: Vec<Vec<[f32; 2]>>,
    drawing: bool,
    position: [u8; 2],
    size: f32,
    picker: Option<Picker>,
    job: Option<Receiver<Result<PathBuf, ReaderError>>>,
    done: Option<PathBuf>,
    error: Option<String>,
}

impl PdfEditor {
    fn select(&mut self, tool: Tool) {
        self.tool = tool;
        (self.position, self.size) = match tool {
            Tool::Signature | Tool::Image => ([88, 90], 150.0),
            Tool::Typed => ([88, 90], 23.0),
            Tool::Text => ([12, 10], 14.0),
            Tool::Numbers => ([50, 96], 11.0),
            Tool::Watermark => ([50, 50], 36.0),
        };
    }

    fn phase(&mut self, ctx: &egui::Context) -> Option<(DocumentId, EditPdfRequest)> {
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(Ok(path)) => {
                    self.done = Some(path);
                    self.job = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error.to_string());
                    self.job = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("Se interrumpió la edición.".to_owned());
                    self.job = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let (id, paths) = self.picker.as_mut()?.dialog().poll(ctx)?;
        let picker = self.picker.take()?;
        let id = id.filter(|id| self.document == Some(*id))?;
        let mut path = paths.into_iter().next()?;
        match picker {
            Picker::Image(_) => {
                self.image = Some(path);
                None
            }
            Picker::Save {
                operation,
                page,
                position,
                size,
                ..
            } => {
                if path.extension().is_none() {
                    path.set_extension("pdf");
                }
                Some((
                    id,
                    EditPdfRequest {
                        output: path,
                        operation,
                        page,
                        position,
                        size,
                    },
                ))
            }
        }
    }

    fn signature(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let width = ui.available_width().clamp(120.0, 420.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, width * 0.42), egui::Sense::drag());
        if response.drag_started() {
            self.drawing =
                self.strokes.len() < 32 && self.strokes.iter().map(Vec::len).sum::<usize>() < 4096;
            if self.drawing {
                self.strokes.push(Vec::new());
            }
        }
        if (response.dragged() || response.drag_started())
            && self.drawing
            && self.strokes.iter().map(Vec::len).sum::<usize>() < 4096
            && let Some(position) = response.interact_pointer_pos()
            && let Some(stroke) = self.strokes.last_mut()
        {
            let point = [
                ((position.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                ((position.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
            ];
            if stroke
                .last()
                .is_none_or(|last| (last[0] - point[0]).hypot(last[1] - point[1]) >= 0.002)
            {
                stroke.push(point);
            }
        }
        if response.drag_stopped() {
            self.drawing = false;
            self.strokes.retain(|stroke| stroke.len() > 1);
        }
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6, visuals.extreme_bg_color);
        painter.rect_stroke(
            rect,
            6,
            visuals.widgets.inactive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        // Subtle baseline guide for cleaner handwriting.
        let guide_y = rect.top() + rect.height() * 0.74;
        painter.hline(
            (rect.left() + 14.0)..=(rect.right() - 14.0),
            guide_y,
            egui::Stroke::new(1.0, colors.border.gamma_multiply(0.6)),
        );
        if self.strokes.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Dibuja tu firma aquí",
                egui::FontId::proportional(13.5),
                visuals.weak_text_color(),
            );
        }
        for stroke in &self.strokes {
            if stroke.len() > 1 {
                let points = stroke
                    .iter()
                    .map(|[x, y]| {
                        egui::pos2(
                            rect.left() + x * rect.width(),
                            rect.top() + y * rect.height(),
                        )
                    })
                    .collect::<Vec<_>>();
                painter.add(egui::Shape::line(
                    points,
                    egui::Stroke::new(2.0, visuals.text_color()),
                ));
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.strokes.is_empty(),
                    egui::Button::new("Deshacer").small(),
                )
                .clicked()
            {
                self.strokes.pop();
            }
            if ui
                .add_enabled(
                    !self.strokes.is_empty(),
                    egui::Button::new("Limpiar").small(),
                )
                .clicked()
            {
                self.strokes.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} trazos", self.strokes.len()))
                        .small()
                        .color(colors.muted),
                );
            });
        });
    }

    fn ready(&self) -> bool {
        match self.tool {
            Tool::Signature => self.strokes.iter().any(|stroke| stroke.len() > 1),
            Tool::Image => self.image.is_some(),
            Tool::Numbers => true,
            Tool::Typed | Tool::Text | Tool::Watermark => !self.text.trim().is_empty(),
        }
    }

    fn operation(&self) -> Option<PdfEdit> {
        let text = || self.text.trim().to_owned();
        match self.tool {
            Tool::Signature => {
                let strokes: Vec<_> = self
                    .strokes
                    .iter()
                    .filter(|stroke| stroke.len() > 1)
                    .cloned()
                    .collect();
                (!strokes.is_empty()).then_some(PdfEdit::Ink(strokes))
            }
            Tool::Typed if !self.text.trim().is_empty() => Some(PdfEdit::TypedSignature(text())),
            Tool::Text if !self.text.trim().is_empty() => Some(PdfEdit::Text(text())),
            Tool::Image => self.image.clone().map(PdfEdit::Image),
            Tool::Numbers => Some(PdfEdit::PageNumbers),
            Tool::Watermark if !self.text.trim().is_empty() => Some(PdfEdit::Watermark(text())),
            _ => None,
        }
    }
}

impl ReaderApp {
    fn bind_pdf_editor(&mut self) {
        let active = self
            .state()
            .document
            .as_ref()
            .filter(|document| matches!(Format::detect(&document.info.path), Ok(Format::Pdf)));
        let identity = active.map(|doc| doc.id);
        let snapshot = active
            .filter(|_| self.pdf_editor.document != identity)
            .map(|doc| (doc.page, doc.info.path.clone()));
        let editor = &mut self.pdf_editor;
        if editor.job.is_none() && editor.picker.is_none() && editor.document != identity {
            *editor = PdfEditor::default();
            if let Some((page, source)) = snapshot {
                editor.document = identity;
                editor.source = Some(source);
                editor.page = page;
            }
            editor.select(Tool::Signature);
        }
    }

    pub(super) fn show_pdf_editor(&mut self, parent: &mut egui::Ui, visible: bool) {
        if !visible && self.pdf_editor.job.is_none() && self.pdf_editor.picker.is_none() {
            return;
        }
        let ctx = parent.ctx().clone();
        if let Some((id, request)) = self.pdf_editor.phase(&ctx) {
            let result = self
                .worker
                .as_ref()
                .ok_or_else(|| {
                    ReaderError::new(ErrorKind::File, "El motor PDF no está disponible.")
                })
                .and_then(|worker| worker.edit_pdf(id, request));
            match result {
                Ok(job) => {
                    self.pdf_editor.error = None;
                    self.pdf_editor.done = None;
                    self.pdf_editor.job = Some(job);
                }
                Err(error) => self.pdf_editor.error = Some(error.to_string()),
            }
        }
        if !visible {
            return;
        }
        self.bind_pdf_editor();
        let active_doc = self
            .tabs
            .iter()
            .find(|tab| Some(tab.reader.id) == self.pdf_editor.document)
            .and_then(|tab| tab.reader.state.document.as_ref())
            .map(|doc| (doc.info.page_count, doc.page));
        let count = active_doc.map_or(0, |(pages, _)| pages);
        let viewer_page = active_doc.map(|(_, page)| page);
        let editor = &mut self.pdf_editor;
        let mut open_copy = None;
        let mut reveal_copy = None;
        self.extensions
            .office_dock(parent, &self.app_paths.data, |ui| {
                let colors = palette(ui);
                if let Some(error) = &editor.error {
                    card(ui, |ui| {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    });
                    ui.add_space(6.0);
                }
                if let Some(path) = &editor.done {
                    card(ui, |ui| {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(
                            RichText::new(format!("Copia guardada · {name}"))
                                .strong()
                                .color(Color32::from_rgb(64, 174, 114)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, true, "Abrir copia").clicked() {
                                open_copy = Some(path.clone());
                            }
                            if ui.button("Mostrar en carpeta").clicked() {
                                reveal_copy = Some(path.clone());
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
                if editor.job.is_some() || editor.picker.is_some() {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(if editor.job.is_some() {
                                "Guardando la copia…"
                            } else {
                                "Esperando el selector de archivos…"
                            });
                        });
                    });
                    return;
                }
                let Some(id) = editor.document.filter(|_| count > 0) else {
                    card(ui, |ui| {
                        ui.label("Abre un archivo PDF para editarlo o añadir una firma visual.");
                    });
                    return;
                };
                let title = editor
                    .source
                    .as_deref()
                    .and_then(std::path::Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();

                // Tool selection card
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            pill(ui, &format!("{count} pág."), colors.muted);
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Elemento a insertar")
                            .small()
                            .color(colors.muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (tool, label) in Tool::ITEMS {
                            if ui.selectable_label(editor.tool == tool, label).clicked()
                                && tool != editor.tool
                            {
                                editor.select(tool);
                            }
                        }
                    });
                });

                ui.add_space(6.0);
                // Content card
                card(ui, |ui| match editor.tool {
                    Tool::Signature => {
                        ui.label(
                            RichText::new(
                                "Firma visual manuscrita (sin certificado criptográfico).",
                            )
                            .small()
                            .color(colors.muted),
                        );
                        ui.add_space(4.0);
                        editor.signature(ui);
                    }
                    Tool::Typed | Tool::Text | Tool::Watermark => {
                        if editor.tool == Tool::Typed {
                            ui.label(
                                RichText::new(
                                    "Firma tipográfica visual (sin certificado criptográfico).",
                                )
                                .small()
                                .color(colors.muted),
                            );
                        }
                        let hint = match editor.tool {
                            Tool::Typed => "Nombre para la firma visual",
                            Tool::Watermark => "Texto de la marca de agua",
                            _ => "Texto que se agregará a la página",
                        };
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.text)
                                .hint_text(hint)
                                .desired_width(ui.available_width())
                                .char_limit(160),
                        );
                        if editor.tool == Tool::Watermark {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for &preset in WATERMARK_PRESETS {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(preset).small())
                                                .selected(editor.text == preset),
                                        )
                                        .clicked()
                                    {
                                        editor.text = preset.to_owned();
                                    }
                                }
                            });
                        }
                    }
                    Tool::Image => {
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, true, "Elegir PNG o JPEG…").clicked() {
                                editor.picker =
                                    Some(Picker::Image(PendingDialog::editor_image(id)));
                            }
                            if editor.image.is_some() && ui.small_button("Quitar").clicked() {
                                editor.image = None;
                            }
                        });
                        if let Some(path) = &editor.image {
                            ui.label(
                                RichText::new(
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                )
                                .small()
                                .color(colors.accent),
                            );
                        }
                    }
                    Tool::Numbers => {
                        ui.label("Agrega el número físico correlativo a cada página del PDF.");
                    }
                });

                ui.add_space(6.0);
                // Placement and size card
                card(ui, |ui| {
                    ui.label(RichText::new("Posición y tamaño").small().strong());
                    ui.add_space(4.0);
                    if editor.tool.all_pages() {
                        pill(ui, &format!("Todas las páginas ({count})"), colors.accent);
                    } else {
                        editor.page = editor.page.min(count - 1);
                        let mut one_based = editor.page + 1;
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Página");
                            ui.add(egui::DragValue::new(&mut one_based).range(1..=count));
                            ui.label(
                                RichText::new(format!("de {count}"))
                                    .small()
                                    .color(colors.muted),
                            );
                            if let Some(current_page) = viewer_page
                                && current_page != editor.page
                                && ui.small_button("Usar actual").clicked()
                            {
                                one_based = current_page + 1;
                            }
                        });
                        editor.page = one_based - 1;
                    }

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Alineación rápida")
                            .small()
                            .color(colors.muted),
                    );
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            for row in ALIGN_GRID {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                                    for (arrow, pos) in row {
                                        let active = editor.position == pos;
                                        if ui
                                            .add_sized(
                                                [26.0, 22.0],
                                                egui::Button::new(arrow).selected(active),
                                            )
                                            .on_hover_text(format!("{} % × {} %", pos[0], pos[1]))
                                            .clicked()
                                        {
                                            editor.position = pos;
                                        }
                                    }
                                });
                            }
                        });
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Ajuste fino").small().color(colors.muted));
                            ui.add(
                                egui::Slider::new(&mut editor.position[0], 0..=100)
                                    .text("X")
                                    .suffix(" %"),
                            );
                            ui.add(
                                egui::Slider::new(&mut editor.position[1], 0..=100)
                                    .text("Y")
                                    .suffix(" %"),
                            );
                        });
                    });

                    ui.add_space(4.0);
                    let width = editor.tool.uses_width();
                    ui.add(
                        egui::Slider::new(
                            &mut editor.size,
                            if width { 48.0..=360.0 } else { 8.0..=72.0 },
                        )
                        .text(if width { "Ancho" } else { "Tamaño" })
                        .suffix(" pt"),
                    );
                });

                ui.add_space(6.0);
                // Export card
                card(ui, |ui| {
                    ui.label(
                        RichText::new("El archivo original se conserva intacto.")
                            .small()
                            .color(colors.muted),
                    );
                    ui.add_space(4.0);
                    if primary(
                        ui,
                        editor.ready() && editor.picker.is_none(),
                        "Guardar copia PDF…",
                    )
                    .clicked()
                        && let Some(operation) = editor.operation()
                    {
                        let stem = editor
                            .source
                            .as_deref()
                            .and_then(std::path::Path::file_stem)
                            .map_or_else(|| "Documento".into(), |name| name.to_string_lossy());
                        editor.error = None;
                        editor.picker = Some(Picker::Save {
                            dialog: PendingDialog::edit_pdf(id, format!("{stem}-editado.pdf")),
                            operation,
                            page: editor.page,
                            position: editor.position.map(|value| f32::from(value) / 100.0),
                            size: editor.size,
                        });
                    }
                });
            });
        if let Some(path) = open_copy {
            self.open_path(path);
        }
        if let Some(path) = reveal_copy {
            let _ = crate::desktop::shell::reveal(&path);
        }
    }
}
