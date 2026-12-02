use super::*;
use crate::source::fingerprint;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Seek},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const IMAGE_BYTES: u64 = 16 * 1024 * 1024;

pub enum PdfEdit {
    Text(String),
    TypedSignature(String),
    Ink(Vec<Vec<[f32; 2]>>),
    Image(PathBuf),
    Watermark(String),
    PageNumbers,
}

pub struct EditPdfRequest {
    pub output: PathBuf,
    pub page: usize,
    /// Relative placement across the available area, measured from top left.
    pub position: [f32; 2],
    /// Font size or image/ink width in PDF points.
    pub size: f32,
    pub operation: PdfEdit,
}

impl PdfiumEngine<'_> {
    pub fn edit_pdf(&mut self, request: EditPdfRequest) -> Result<PathBuf, ReaderError> {
        let EditPdfRequest {
            output,
            page,
            position,
            size,
            operation,
        } = request;
        if !self.legacy_pdf {
            return Err(invalid("Abre un PDF para editar sus páginas."));
        }
        if !valid_point(&position) || !(8.0..=360.0).contains(&size) {
            return Err(invalid(
                "La posición o el tamaño del elemento no son válidos.",
            ));
        }
        if !output
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
        {
            return Err(invalid("Guarda la copia con extensión .pdf."));
        }
        match output.symlink_metadata() {
            Ok(_) => return Err(invalid("Elige un archivo nuevo para guardar la copia.")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(storage("No se pudo inspeccionar el destino.", e)),
        }

        let image = validate_operation(&operation)?;
        let mark_guard = self
            .mark_store
            .as_deref()
            .map(crate::annotations::lock)
            .transpose()?;
        self.refresh_marks()?;
        let source = self
            .source
            .as_deref()
            .ok_or_else(|| invalid("Falta el PDF de origen."))?;
        let identity =
            fingerprint(source).ok_or_else(|| invalid("No se pudo consultar el PDF de origen."))?;
        let changed = "El PDF cambió en disco. Recárgalo antes de exportar.";
        if self.prepared_signature.as_deref() != Some(format!("pdf:{identity:016x}").as_str()) {
            return Err(invalid(changed));
        }
        let original = self.document()?;
        if !matches!(
            original.permissions().security_handler_revision(),
            Ok(PdfSecurityHandlerRevision::Unprotected)
        ) || !original.signatures().is_empty()
        {
            return Err(ReaderError::new(
                ErrorKind::Protected,
                "El editor requiere un PDF sin cifrado ni firmas digitales.",
            ));
        }
        let total = original.pages().len() as usize;
        if page >= total {
            return Err(invalid("Elige una página del documento actual."));
        }

        // Clone the loaded document and annotations on disk; PDFium reads this copy on demand.
        let (_scratch, mut file) = Scratch::create(&self.data_directory)
            .map_err(|e| storage("No se pudo preparar la copia de edición.", e))?;
        original
            .save_to_writer(&mut file)
            .map_err(map_render_error)?;
        drop(mark_guard);
        if fingerprint(source) != Some(identity) {
            return Err(invalid(changed));
        }
        file.rewind()
            .map_err(|e| storage("No se pudo leer la copia de edición.", e))?;
        let mut document = self
            .pdfium
            .load_pdf_from_reader(file, None)
            .map_err(map_render_error)?;
        let font = if matches!(operation, PdfEdit::TypedSignature(_)) {
            document.fonts_mut().times_italic()
        } else {
            document.fonts_mut().helvetica()
        };
        let pages = if matches!(operation, PdfEdit::PageNumbers | PdfEdit::Watermark(_)) {
            0..total
        } else {
            page..page + 1
        };
        for index in pages {
            let mut page = document
                .pages()
                .get(index as i32)
                .map_err(map_render_error)?;
            page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
            let placement = Placement::new(&page)?;
            let mut object = match &operation {
                PdfEdit::Ink(strokes) => add_ink(
                    &document,
                    &mut page,
                    strokes,
                    size.min(placement.width),
                    placement.height,
                )?,
                PdfEdit::Image(_) => {
                    let image = image.as_ref().expect("image input was decoded");
                    let aspect = image.height() as f32 / image.width() as f32;
                    let width = size.min(placement.width).min(placement.height / aspect);
                    page.objects_mut()
                        .create_image_object(
                            PdfPoints::ZERO,
                            PdfPoints::ZERO,
                            image,
                            Some(PdfPoints::new(width)),
                            Some(PdfPoints::new(width * aspect)),
                        )
                        .map_err(map_render_error)?
                }
                _ => {
                    let number;
                    let text = match &operation {
                        PdfEdit::PageNumbers => {
                            number = (index + 1).to_string();
                            &number
                        }
                        PdfEdit::Text(text)
                        | PdfEdit::TypedSignature(text)
                        | PdfEdit::Watermark(text) => text,
                        _ => unreachable!("handled above"),
                    };
                    let mut object = page
                        .objects_mut()
                        .create_text_object(
                            PdfPoints::ZERO,
                            PdfPoints::ZERO,
                            text,
                            font,
                            PdfPoints::new(size),
                        )
                        .map_err(map_render_error)?;
                    if matches!(operation, PdfEdit::Watermark(_)) {
                        object
                            .set_fill_color(PdfColor::new(80, 80, 80, 84))
                            .map_err(map_render_error)?;
                    }
                    object
                }
            };
            placement.position(&mut object, position)?;
            page.regenerate_content().map_err(map_render_error)?;
        }
        crate::fileops::atomic_write_new(&output, |output| {
            document.save_to_writer(output).map_err(io::Error::other)?;
            if fingerprint(source) != Some(identity) {
                return Err(io::Error::other(changed));
            }
            Ok(())
        })
        .map_err(|e| storage("No se pudo guardar el PDF editado.", e))?;
        Ok(output)
    }
}

fn add_ink<'a>(
    document: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    strokes: &[Vec<[f32; 2]>],
    width: f32,
    page_height: f32,
) -> Result<PdfPageObject<'a>, ReaderError> {
    let height = (width * 0.4).min(page_height);
    let mut path = PdfPagePathObject::new(
        document,
        PdfPoints::ZERO,
        PdfPoints::ZERO,
        Some(PdfColor::BLACK),
        Some(PdfPoints::new(1.6)),
        None,
    )
    .map_err(map_render_error)?;
    for stroke in strokes {
        let [x, y] = stroke[0];
        path.move_to(PdfPoints::new(x * width), PdfPoints::new(-y * height))
            .map_err(map_render_error)?;
        for &[x, y] in &stroke[1..] {
            path.line_to(PdfPoints::new(x * width), PdfPoints::new(-y * height))
                .map_err(map_render_error)?;
        }
    }
    page.objects_mut()
        .add_object(PdfPageObject::Path(path))
        .map_err(map_render_error)
}

fn valid_point(point: &[f32; 2]) -> bool {
    point.iter().all(|value| (0.0..=1.0).contains(value))
}

fn invalid(message: &str) -> ReaderError {
    ReaderError::new(ErrorKind::File, message)
}

fn storage(message: &str, error: io::Error) -> ReaderError {
    invalid(message).with_details(error.to_string())
}

fn validate_operation(operation: &PdfEdit) -> Result<Option<DynamicImage>, ReaderError> {
    match operation {
        PdfEdit::Image(path) => read_image(path).map(Some),
        PdfEdit::Text(text) | PdfEdit::TypedSignature(text) | PdfEdit::Watermark(text) => {
            validate_text(text)?;
            Ok(None)
        }
        PdfEdit::Ink(strokes) => {
            if strokes.is_empty()
                || strokes.len() > 32
                || strokes.iter().map(Vec::len).sum::<usize>() > 4096
                || strokes
                    .iter()
                    .any(|stroke| stroke.len() < 2 || !stroke.iter().all(valid_point))
            {
                return Err(invalid("Dibuja una firma con entre 2 y 4096 puntos."));
            }
            Ok(None)
        }
        PdfEdit::PageNumbers => Ok(None),
    }
}

fn validate_text(text: &str) -> Result<(), ReaderError> {
    if text.trim().is_empty() || text.chars().count() > 160 {
        return Err(invalid(
            "Escribe entre 1 y 160 caracteres en una sola línea.",
        ));
    }
    // The built-in PDF fonts support Latin text through their standard encoding.
    if text.chars().any(|ch| !matches!(ch, ' '..='~' | '\u{00a0}'..='\u{00ff}' | '€' | '–' | '—' | '‘' | '’' | '“' | '”')) {
        return Err(invalid("Usa texto latino de una sola línea, con letras acentuadas si las necesitas."));
    }
    Ok(())
}

fn read_image(path: &Path) -> Result<DynamicImage, ReaderError> {
    let metadata = path
        .metadata()
        .map_err(|e| storage("No se pudo inspeccionar la imagen.", e))?;
    if !metadata.is_file() || metadata.len() > IMAGE_BYTES {
        return Err(invalid("Elige un archivo de imagen de hasta 16 MiB."));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(IMAGE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| storage("No se pudo leer la imagen.", e))?;
    if bytes.len() as u64 > IMAGE_BYTES {
        return Err(invalid("La imagen debe ocupar como máximo 16 MiB."));
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| storage("No se pudo identificar la imagen.", e))?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(invalid("Elige una imagen PNG o JPEG."));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|error| {
        invalid("No se pudo decodificar la imagen. El máximo es 4096 × 4096 píxeles.")
            .with_details(error.to_string())
    })
}

struct Placement {
    origin: [f32; 2],
    right: [f32; 2],
    down: [f32; 2],
    width: f32,
    height: f32,
}

impl Placement {
    fn new(page: &PdfPage<'_>) -> Result<Self, ReaderError> {
        const SIDE: i32 = 100_000;
        let config = PdfRenderConfig::new().set_fixed_size(SIDE, SIDE);
        let convert = |x, y| {
            page.pixels_to_points(x, y, &config)
                .map(|(x, y)| [x.value, y.value])
                .map_err(map_render_error)
        };
        let origin = convert(0, 0)?;
        let right = convert(SIDE, 0)?;
        let down = convert(0, SIDE)?;
        let right = [right[0] - origin[0], right[1] - origin[1]];
        let down = [down[0] - origin[0], down[1] - origin[1]];
        let width = right[0].hypot(right[1]);
        let height = down[0].hypot(down[1]);
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
            return Err(invalid("No se pudo determinar el tamaño de la página."));
        }
        Ok(Self {
            origin,
            right: right.map(|value| value / width),
            down: down.map(|value| value / height),
            width,
            height,
        })
    }

    fn position(
        &self,
        object: &mut PdfPageObject<'_>,
        position: [f32; 2],
    ) -> Result<(), ReaderError> {
        let bounds = object.bounds().map_err(map_render_error)?;
        let width = bounds.width().value;
        let height = bounds.height().value;
        if width > self.width || height > self.height {
            return Err(invalid(
                "El elemento no cabe en la página. Reduce su tamaño.",
            ));
        }
        object
            .translate(
                PdfPoints::new(-bounds.left().value),
                PdfPoints::new(-bounds.top().value),
            )
            .map_err(map_render_error)?;
        let angle = -self.right[1].atan2(self.right[0]).to_degrees();
        object
            .rotate_clockwise_degrees(angle)
            .map_err(map_render_error)?;
        let dx = (self.width - width) * position[0];
        let dy = (self.height - height) * position[1];
        object
            .translate(
                PdfPoints::new(self.origin[0] + self.right[0] * dx + self.down[0] * dy),
                PdfPoints::new(self.origin[1] + self.right[1] * dx + self.down[1] * dy),
            )
            .map_err(map_render_error)
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn create(root: &Path) -> io::Result<(Self, File)> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(root)?;
        let mut options = OpenOptions::new();
        options.create_new(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        for _ in 0..100 {
            let path = root.join(format!(
                "edit-{}-{}.pdf.tmp",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match options.open(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("No se pudo reservar un archivo temporal."))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_input_rejects_nonfinite_positions_and_unsupported_text() {
        assert!(valid_point(&[0.0, 1.0]));
        assert!(!valid_point(&[f32::NAN, 0.2]));
        assert!(validate_text("Firmó López").is_ok());
        for text in ["", "dos\nlíneas", "α", "emoji 🙂"] {
            assert!(validate_text(text).is_err());
        }
    }

    #[test]
    #[ignore = "Requires the native PDFium 7881 library"]
    fn editor_exports_objects_without_replacing_the_loaded_pdf() {
        let pdfium = bind_pdfium().unwrap();
        let workspace = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let source = workspace.join("tests/fixtures/reading-sample.pdf");
        let before = fs::read(&source).unwrap();
        let data = workspace
            .join("artifacts")
            .join(format!("pdf-editor-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let mut engine = PdfiumEngine::with_data_directory(&pdfium, data.clone());
        let opened = engine.open(&source).unwrap();
        let original_objects = engine
            .document()
            .unwrap()
            .pages()
            .get(0)
            .unwrap()
            .objects()
            .len();
        let request = |output, operation| EditPdfRequest {
            output,
            operation,
            page: 0,
            position: [0.5, 0.8],
            size: 22.0,
        };
        let signed = data.join("signature.pdf");
        assert_eq!(
            engine
                .edit_pdf(request(
                    signed.clone(),
                    PdfEdit::TypedSignature("Firma CrabPDF".into())
                ))
                .unwrap(),
            signed,
        );
        let copy = pdfium.load_pdf_from_file(&signed, None).unwrap();
        assert_eq!(copy.pages().len() as usize, opened.page_count);
        assert!(
            copy.pages()
                .get(0)
                .unwrap()
                .text()
                .unwrap()
                .all()
                .contains("Firma CrabPDF")
        );
        drop(copy);
        assert!(
            engine
                .edit_pdf(request(signed, PdfEdit::PageNumbers))
                .is_err()
        );
        let with_ink = data.join("ink.pdf");
        engine
            .edit_pdf(request(
                with_ink.clone(),
                PdfEdit::Ink(vec![vec![[0.0, 0.7], [0.5, 0.1], [1.0, 0.45]]]),
            ))
            .unwrap();
        let copy = pdfium.load_pdf_from_file(&with_ink, None).unwrap();
        assert_eq!(
            copy.pages().get(0).unwrap().objects().len(),
            original_objects + 1
        );
        assert!(
            copy.pages()
                .get(0)
                .unwrap()
                .objects()
                .iter()
                .any(|object| matches!(object, PdfPageObject::Path(_)))
        );
        drop(copy);
        let png = data.join("stamp.png");
        image::RgbaImage::from_pixel(18, 9, image::Rgba([18, 44, 222, 132]))
            .save(&png)
            .unwrap();
        let stamped = data.join("stamped.pdf");
        engine
            .edit_pdf(request(stamped.clone(), PdfEdit::Image(png)))
            .unwrap();
        let copy = pdfium.load_pdf_from_file(&stamped, None).unwrap();
        assert_eq!(
            copy.pages().get(0).unwrap().objects().len(),
            original_objects + 1
        );
        assert!(
            copy.pages()
                .get(0)
                .unwrap()
                .objects()
                .iter()
                .any(|object| object.as_image_object().is_some())
        );
        assert_eq!(fs::read(&source).unwrap(), before);
        assert!(
            !fs::read_dir(&data)
                .unwrap()
                .flatten()
                .any(|item| item.file_name().to_string_lossy().starts_with("edit-"))
        );
    }
}
