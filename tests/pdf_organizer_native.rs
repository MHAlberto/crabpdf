use crabpdf::engine::{PdfEngine, PdfiumEngine, bind_pdfium};
use crabpdf_runtime::pdfium::editing::{EditPdfRequest, PdfEdit};
use crabpdf_runtime::pdfium::organize::{OrganizeMode, OrganizeRequest};
use pdfium_render::prelude::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

fn make_pdf(pdfium: &Pdfium, path: &Path, widths: &[f32]) {
    let mut document = pdfium.create_new_pdf().unwrap();
    for &width in widths {
        document
            .pages_mut()
            .create_page_at_end(PdfPagePaperSize::new_custom(
                PdfPoints::new(width),
                PdfPoints::new(300.0),
            ))
            .unwrap();
    }
    document.save_to_file(path).unwrap();
}

fn request(root: &Path, name: &str, mode: OrganizeMode, ranges: &str) -> OrganizeRequest {
    OrganizeRequest {
        output: root.join(name),
        ranges: ranges.into(),
        explicit_pages: None,
        mode,
        attachments: Vec::new(),
        rotation: 0,
        cancelled: Arc::new(AtomicBool::new(false)),
    }
}

fn widths(pdfium: &Pdfium, path: &Path) -> Vec<f32> {
    let document = pdfium.load_pdf_from_file(path, None).unwrap();
    (0..document.pages().len())
        .map(|index| document.pages().get(index).unwrap().width().value)
        .collect()
}

#[test]
#[ignore = "Requires the native PDFium 7881 library"]
fn organizer_preserves_order_rotates_copies_and_never_overwrites() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("artifacts")
        .join(format!(
            "organizer-native-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
    fs::create_dir_all(&root).unwrap();
    let pdfium = bind_pdfium().unwrap();
    let original = root.join("Origen ñ.pdf");
    let extra = root.join("Extra.pdf");
    make_pdf(&pdfium, &original, &[100.0, 200.0, 300.0]);
    make_pdf(&pdfium, &extra, &[400.0]);
    let original_bytes = fs::read(&original).unwrap();
    let mut engine = PdfiumEngine::with_data_directory(&pdfium, root.join("profile"));
    engine.open(&original).unwrap();

    let mut reorder = request(&root, "Nuevo orden.pdf", OrganizeMode::Reorder, "");
    reorder.explicit_pages = Some(vec![3, 1, 2]);
    let output = engine.organize_pdf(reorder).unwrap();
    assert_eq!(widths(&pdfium, &output[0]), [300.0, 100.0, 200.0]);

    let mut rotation = request(&root, "Giro.pdf", OrganizeMode::Remove, "2");
    rotation.rotation = 1;
    let output = engine.organize_pdf(rotation).unwrap();
    let rotated = pdfium.load_pdf_from_file(&output[0], None).unwrap();
    assert_eq!(rotated.pages().len(), 2);
    assert_eq!(
        rotated.pages().get(0).unwrap().rotation().unwrap(),
        PdfPageRenderRotation::Degrees90
    );

    let parts = engine
        .organize_pdf(request(&root, "Partes.pdf", OrganizeMode::Split, "2-3;1"))
        .unwrap();
    assert_eq!(
        parts,
        [root.join("Partes-001.pdf"), root.join("Partes-002.pdf")]
    );
    assert_eq!(widths(&pdfium, &parts[0]), [200.0, 300.0]);
    assert_eq!(widths(&pdfium, &parts[1]), [100.0]);

    let mut merge = request(&root, "Unión.pdf", OrganizeMode::Merge, "");
    merge.attachments.push(extra);
    let output = engine.organize_pdf(merge).unwrap();
    assert_eq!(widths(&pdfium, &output[0]), [100.0, 200.0, 300.0, 400.0]);

    assert!(
        engine
            .organize_pdf(request(&root, "Origen ñ.pdf", OrganizeMode::Extract, "1"))
            .is_err()
    );
    assert!(
        engine
            .organize_pdf(request(&root, "Partes.pdf", OrganizeMode::Split, "1;2"))
            .is_err()
    );
    assert_eq!(fs::read(&original).unwrap(), original_bytes);
    assert_eq!(widths(&pdfium, &parts[0]), [200.0, 300.0]);

    let cancelled = request(&root, "Cancelado.pdf", OrganizeMode::Extract, "1");
    cancelled.cancelled.store(true, Ordering::Relaxed);
    assert!(engine.organize_pdf(cancelled).is_err());
    assert!(!root.join("Cancelado.pdf").exists());

    fs::OpenOptions::new()
        .append(true)
        .open(&original)
        .unwrap()
        .write_all(b"\n% PDF updated outside CrabPDF\n")
        .unwrap();
    let organize = request(&root, "Desactualizado.pdf", OrganizeMode::Extract, "1");
    let edited = root.join("Edición desactualizada.pdf");
    let organize_error = engine.organize_pdf(organize).unwrap_err();
    let edit_error = engine
        .edit_pdf(EditPdfRequest {
            output: edited.clone(),
            page: 0,
            position: [0.5, 0.5],
            size: 18.0,
            operation: PdfEdit::PageNumbers,
        })
        .unwrap_err();
    for error in [organize_error, edit_error] {
        assert!(error.to_string().contains("Recárgalo"));
    }
    assert!(!root.join("Desactualizado.pdf").exists());
    assert!(!edited.exists());
}
