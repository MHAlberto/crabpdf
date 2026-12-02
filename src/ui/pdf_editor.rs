use super::*;
use crate::desktop::dialogs::PendingDialog;
use crabpdf_application::formats::Format;
use crabpdf_runtime::pdfium::editing::{EditPdfRequest, PdfEdit};
use std::sync::mpsc::{Receiver, TryRecvError};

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
            Tool::Signature | Tool::Image => ([90, 88], 150.0),
            Tool::Typed => ([90, 88], 23.0),
            Tool::Text => ([8, 10], 14.0),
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
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80))
                }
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
        let width = ui.available_width().clamp(120.0, 420.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, width * 0.40), egui::Sense::drag());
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
        let palette = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6, palette.extreme_bg_color);
        painter.rect_stroke(
            rect,
            6,
            palette.widgets.inactive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if self.strokes.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Dibuja tu firma aquí",
                egui::FontId::proportional(14.0),
                palette.weak_text_color(),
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
                    egui::Stroke::new(2.0, palette.text_color()),
                ));
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.strokes.is_empty(),
                    egui::Button::new("Deshacer trazo"),
                )
                .clicked()
            {
                self.strokes.pop();
            }
            if ui
                .add_enabled(!self.strokes.is_empty(), egui::Button::new("Limpiar firma"))
                .clicked()
            {
                self.strokes.clear();
            }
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
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }
                Err(error) => self.pdf_editor.error = Some(error.to_string()),
            }
        }
        if !visible {
            return;
        }
        self.bind_pdf_editor();
        let count = self
            .tabs
            .iter()
            .find(|tab| Some(tab.reader.id) == self.pdf_editor.document)
            .and_then(|tab| tab.reader.state.document.as_ref())
            .map(|doc| doc.info.page_count)
            .unwrap_or_default();
        let editor = &mut self.pdf_editor;
        let mut open_copy = None;
        self.extensions
            .office_dock(parent, &self.app_paths.data, |ui| {
                if let Some(error) = &editor.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if let Some(path) = &editor.done {
                    ui.horizontal_wrapped(|ui| {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(format!("Copia guardada · {name}"));
                        if ui.button("Abrir copia").clicked() {
                            open_copy = Some(path.clone());
                        }
                    });
                }
                if editor.job.is_some() || editor.picker.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if editor.job.is_some() {
                            "Guardando la copia…"
                        } else {
                            "Esperando el selector de archivos…"
                        });
                    });
                    return;
                }
                let Some(id) = editor.document.filter(|_| count > 0) else {
                    ui.label("Abre un PDF y vuelve a elegir Editar y firmar.");
                    return;
                };
                let title = editor
                    .source
                    .as_deref()
                    .and_then(std::path::Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy();
                ui.label(egui::RichText::new(title).strong());
                ui.horizontal_wrapped(|ui| {
                    for (tool, label) in Tool::ITEMS {
                        if ui.selectable_label(editor.tool == tool, label).clicked()
                            && tool != editor.tool
                        {
                            editor.select(tool);
                        }
                    }
                });
                ui.separator();
                match editor.tool {
                    Tool::Signature => {
                        ui.weak("Firma visual. La copia carece de un certificado digital.");
                        editor.signature(ui);
                    }
                    Tool::Typed | Tool::Text | Tool::Watermark => {
                        if editor.tool == Tool::Typed {
                            ui.weak("Firma visual. La copia carece de un certificado digital.");
                        }
                        let hint = match editor.tool {
                            Tool::Typed => "Nombre para la firma visual",
                            Tool::Watermark => "Texto de la marca de agua",
                            _ => "Texto que se agregará a la página",
                        };
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.text)
                                .hint_text(hint)
                                .char_limit(160),
                        );
                    }
                    Tool::Image => {
                        if ui.button("Elegir PNG o JPEG…").clicked() {
                            editor.picker = Some(Picker::Image(PendingDialog::editor_image(id)));
                        }
                        if let Some(path) = &editor.image {
                            ui.weak(path.file_name().unwrap_or_default().to_string_lossy());
                        }
                    }
                    Tool::Numbers => {
                        ui.label("Agrega el número físico de cada página.");
                    }
                }
                ui.add_space(4.0);
                if editor.tool.all_pages() {
                    ui.weak(format!("Se aplicará a las {count} páginas."));
                } else {
                    editor.page = editor.page.min(count - 1);
                    let mut one_based = editor.page + 1;
                    ui.horizontal(|ui| {
                        ui.label("Página");
                        ui.add(egui::DragValue::new(&mut one_based).range(1..=count));
                        ui.weak(format!("de {count}"));
                    });
                    editor.page = one_based - 1;
                }
                ui.add(
                    egui::Slider::new(&mut editor.position[0], 0..=100)
                        .text("Horizontal")
                        .suffix(" %"),
                );
                ui.add(
                    egui::Slider::new(&mut editor.position[1], 0..=100)
                        .text("Vertical")
                        .suffix(" %"),
                );
                ui.weak("0 % sitúa el elemento arriba o a la izquierda.");
                let width = editor.tool.uses_width();
                ui.add(
                    egui::Slider::new(
                        &mut editor.size,
                        if width { 48.0..=360.0 } else { 8.0..=72.0 },
                    )
                    .text(if width { "Ancho" } else { "Tamaño de texto" })
                    .suffix(" pt"),
                );
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.weak("El archivo original se conserva.");
                    if ui
                        .add_enabled(
                            editor.ready() && editor.picker.is_none(),
                            egui::Button::new("Guardar copia PDF…"),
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
    }
}
