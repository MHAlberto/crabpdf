//! Native export adapter; only the runtime document owner calls it.
use super::*;
use crate::application::printing::{ColorMode, SheetFace};
use crate::printing::{CancelToken, PreviewRaster, render_face_preview};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintPermission {
    Full,
    LowQualityOnly,
    Denied,
}

#[derive(Clone, Debug)]
pub struct PrintSourceInfo {
    pub source_path: std::path::PathBuf,
    pub revision: u64,
    pub has_unsaved_marks: bool,
    pub is_native_pdf: bool,
    pub permission: PrintPermission,
    pub page_sizes: Vec<PageSize>,
}

impl<'a> PdfiumEngine<'a> {
    pub fn print_permission(&self) -> Result<PrintPermission, ReaderError> {
        let perms = self.document()?.permissions();
        if perms.can_print_high_quality().unwrap_or(false) {
            Ok(PrintPermission::Full)
        } else if perms.can_print_only_low_quality().unwrap_or(false) {
            Ok(PrintPermission::LowQualityOnly)
        } else {
            Ok(PrintPermission::Denied)
        }
    }

    pub fn print_source_info(&self) -> Result<PrintSourceInfo, ReaderError> {
        let doc = self.document()?;
        let permission = self.print_permission()?;
        let page_sizes = doc
            .pages()
            .page_sizes()
            .map_err(map_render_error)?
            .into_iter()
            .map(|r| PageSize {
                width: r.width().value,
                height: r.height().value,
            })
            .collect();
        let source_path = self.source.clone().ok_or_else(|| {
            ReaderError::new(
                ErrorKind::File,
                "El documento abierto no tiene ruta de origen.",
            )
        })?;
        Ok(PrintSourceInfo {
            source_path,
            revision: self.revision,
            has_unsaved_marks: !self.marks.is_empty(),
            is_native_pdf: self.legacy_pdf,
            permission,
            page_sizes,
        })
    }

    /// Exports an immutable on-disk PDF snapshot for the isolated print worker when the
    /// open document has unsaved marks or originated from a non-PDF format.
    pub fn export_print_snapshot(
        &mut self,
        path: &Path,
        cancel: &CancelToken,
    ) -> Result<(), ReaderError> {
        cancel.check()?;
        let _guard = self
            .mark_store
            .as_deref()
            .map(crate::annotations::lock)
            .transpose()?;
        self.refresh_marks()?;
        cancel.check()?;
        if path.exists() {
            return Err(ReaderError::new(
                ErrorKind::File,
                "La instantánea temporal de impresión ya existe.",
            ));
        }
        if self.print_permission()? == PrintPermission::Denied {
            return Err(ReaderError::new(
                ErrorKind::Protected,
                "Este PDF prohíbe la impresión según sus permisos.",
            ));
        }
        let document = self.document()?;
        crate::fileops::atomic_write(path, |output| {
            document
                .save_to_writer(output)
                .map_err(std::io::Error::other)
        })
        .map_err(|error| {
            ReaderError::new(
                ErrorKind::File,
                "No se pudo crear la instantánea temporal de impresión.",
            )
            .with_details(error.to_string())
        })
    }

    pub fn render_print_preview(
        &self,
        face: &SheetFace,
        face_index: usize,
        max_side_px: u32,
        color: ColorMode,
        include_annotations: bool,
        cancel: &CancelToken,
    ) -> Result<PreviewRaster, ReaderError> {
        let doc = self.document()?;
        render_face_preview(
            doc,
            face,
            face_index,
            max_side_px,
            color,
            include_annotations,
            cancel,
        )
    }

    pub fn prepare_print(&mut self, path: &Path, range: &str) -> Result<(), ReaderError> {
        let _guard = self
            .mark_store
            .as_deref()
            .map(crate::annotations::lock)
            .transpose()?;
        self.refresh_marks()?;
        if path.exists() {
            return Err(ReaderError::new(
                ErrorKind::File,
                "La copia de impresión ya existe.",
            ));
        }
        let original = self.document()?;
        if !original
            .permissions()
            .can_print_high_quality()
            .unwrap_or(false)
        {
            return Err(ReaderError::new(
                ErrorKind::Protected,
                "Este PDF restringe la impresión de alta calidad.",
            ));
        }
        let range =
            crate::application::printing::pages(range, original.pages().len().max(0) as usize)
                .map_err(|message| ReaderError::new(ErrorKind::File, message))?;
        let mut prepared = self.pdfium.create_new_pdf().map_err(map_render_error)?;
        prepared
            .pages_mut()
            .copy_pages_from_document(original, &range, 0)
            .map_err(map_render_error)?;
        crate::fileops::atomic_write(path, |output| {
            prepared
                .save_to_writer(output)
                .map_err(std::io::Error::other)
        })
        .map_err(|error| {
            ReaderError::new(ErrorKind::File, "No se pudo preparar la impresión.")
                .with_details(error.to_string())
        })
    }

    pub fn save_copy(&mut self, path: &Path) -> Result<(), ReaderError> {
        let _guard = self
            .mark_store
            .as_deref()
            .map(crate::annotations::lock)
            .transpose()?;
        self.refresh_marks()?;
        for index in 0..self.djvu_words.len() {
            self.ensure_djvu_text(index)?;
        }
        if self
            .source
            .as_ref()
            .and_then(|p| p.canonicalize().ok())
            .zip(path.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
        {
            return Err(ReaderError::new(
                ErrorKind::File,
                "Elige otro archivo para guardar la copia; el documento de origen está abierto.",
            ));
        }
        let document = self.document()?;
        crate::fileops::atomic_write(path, |file| {
            document.save_to_writer(file).map_err(std::io::Error::other)
        })
        .map_err(|e| {
            ReaderError::new(
                ErrorKind::File,
                "No se pudo guardar la copia del documento.",
            )
            .with_details(e.to_string())
        })
    }
}
