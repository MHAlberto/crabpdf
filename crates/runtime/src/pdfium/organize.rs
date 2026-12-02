//! Page organization on the serial PDFium owner.
use super::*;
use crate::{fileops::atomic_write_new, formats::Format, source::fingerprint};
use std::{
    fs, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const MAX_PAGES: usize = 50_000;
const MAX_PARTS: usize = 64;
pub const MAX_ATTACHMENTS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OrganizeMode {
    #[default]
    Extract,
    Remove,
    Reorder,
    Split,
    Merge,
}

pub struct OrganizeRequest {
    pub output: PathBuf,
    pub ranges: String,
    pub explicit_pages: Option<Vec<usize>>,
    pub mode: OrganizeMode,
    pub attachments: Vec<PathBuf>,
    pub rotation: u8,
    pub cancelled: Arc<AtomicBool>,
}

fn error(message: &str) -> ReaderError {
    ReaderError::new(ErrorKind::File, message)
}

fn engine_error(cause: PdfiumError) -> ReaderError {
    ReaderError::new(
        ErrorKind::Render,
        "No se pudieron organizar las páginas del PDF.",
    )
    .with_details(cause.to_string())
}

fn cancelled(flag: &AtomicBool) -> Result<(), ReaderError> {
    if flag.load(Ordering::Relaxed) {
        return Err(error("Exportación cancelada."));
    }
    Ok(())
}

fn page_order(input: &str, pages: usize) -> Result<Vec<usize>, ReaderError> {
    let index = |number: &str| {
        number
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|i| (1..=pages).contains(i))
            .ok_or_else(|| error("Indica páginas válidas, por ejemplo 3,1-2."))
    };
    let mut order = Vec::new();
    for item in input.split(',') {
        let (start, end) = match item.split_once('-') {
            Some((start, end)) => (index(start)?, index(end)?),
            None => {
                let page = index(item)?;
                (page, page)
            }
        };
        if end < start {
            return Err(error("Un rango debe ir de la página menor a la mayor."));
        }
        if order.len() + end - start + 1 > MAX_PAGES {
            return Err(error("La operación excede el máximo de 50 000 páginas."));
        }
        order.extend(start..=end);
    }
    Ok(order)
}

fn export_groups(
    mode: OrganizeMode,
    ranges: &str,
    pages: usize,
    explicit_pages: Option<&[usize]>,
) -> Result<Vec<Vec<usize>>, ReaderError> {
    if !(1..=MAX_PAGES).contains(&pages) || ranges.len() > 4096 {
        return Err(error(
            "El número de páginas o la longitud del rango excede el límite.",
        ));
    }

    let selection = || match explicit_pages {
        Some(order)
            if !order.is_empty()
                && order.len() <= MAX_PAGES
                && order.iter().all(|page| (1..=pages).contains(page)) =>
        {
            Ok(order.to_vec())
        }
        Some(_) => Err(error("Selecciona páginas válidas.")),
        None => page_order(ranges, pages),
    };
    if explicit_pages.is_some() && matches!(mode, OrganizeMode::Merge | OrganizeMode::Split) {
        return Err(error("Esta operación no admite una selección visual."));
    }
    let order = match mode {
        OrganizeMode::Merge => (1..=pages).collect(),
        OrganizeMode::Split => {
            let mut groups = Vec::new();
            let mut total = 0;
            for group in ranges.split(';') {
                if groups.len() == MAX_PARTS {
                    return Err(error("Separa entre 2 y 64 rangos con punto y coma."));
                }
                let order = page_order(group, pages)?;
                total += order.len();
                if total > MAX_PAGES {
                    return Err(error("La operación excede el máximo de 50 000 páginas."));
                }
                groups.push(order);
            }
            if groups.len() < 2 {
                return Err(error("Separa entre 2 y 64 rangos con punto y coma."));
            }
            return Ok(groups);
        }
        OrganizeMode::Extract => selection()?,
        OrganizeMode::Remove | OrganizeMode::Reorder => {
            let selected = selection()?;
            let mut encountered = vec![false; pages];
            for page in &selected {
                encountered[page - 1] = true;
            }
            if mode == OrganizeMode::Remove {
                let remaining: Vec<_> = (1..=pages).filter(|p| !encountered[p - 1]).collect();
                if remaining.is_empty() {
                    return Err(error("Debe quedar al menos una página."));
                }
                remaining
            } else {
                if selected.len() != pages || !encountered.iter().all(|&page| page) {
                    return Err(error(
                        "Indica cada página exactamente una vez en el nuevo orden.",
                    ));
                }
                selected
            }
        }
    };
    Ok(vec![order])
}

fn allow_pages(document: &PdfDocument<'_>) -> Result<(), ReaderError> {
    let permits = document.permissions();
    if !matches!(
        permits.security_handler_revision(),
        Ok(PdfSecurityHandlerRevision::Unprotected)
    ) {
        return Err(ReaderError::new(
            ErrorKind::Protected,
            "Organizar PDF requiere archivos sin cifrado.",
        ));
    }
    if !document.signatures().is_empty()
        || document
            .form()
            .is_some_and(|form| form.form_type() != PdfFormType::None)
    {
        return Err(ReaderError::new(
            ErrorKind::Protected,
            "Para conservar su estructura, Organizar PDF no admite firmas ni formularios interactivos.",
        ));
    }
    Ok(())
}

fn output_paths(output: &Path, groups: usize) -> Result<Vec<PathBuf>, ReaderError> {
    if !matches!(Format::detect(output), Ok(Format::Pdf))
        || !output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err(error("Elige un nombre nuevo con extensión .pdf."));
    }
    let mut paths = Vec::with_capacity(groups);
    if groups == 1 {
        paths.push(output.to_owned());
    } else {
        let stem = output
            .file_stem()
            .ok_or_else(|| error("Indica un nombre de salida."))?;
        for index in 1..=groups {
            let mut name = stem.to_owned();
            name.push(format!("-{index:03}.pdf"));
            paths.push(output.with_file_name(name));
        }
    }
    for path in &paths {
        match fs::symlink_metadata(path) {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => {}
            _ => {
                return Err(error(
                    "La salida ya existe o no se puede consultar. Elige otro nombre.",
                ));
            }
        }
    }
    Ok(paths)
}

fn copy_order<'a>(
    target: &mut PdfDocument<'a>,
    source: &PdfDocument<'a>,
    order: &[usize],
    flag: &AtomicBool,
) -> Result<(), ReaderError> {
    // Keep ordered ranges. The print parser sorts and merges ranges, which would
    // lose the order and repetitions intentionally entered in this tool.
    for chunk in order.chunks(256) {
        cancelled(flag)?;
        let mut range = String::new();
        let mut pending = chunk.iter().copied().peekable();
        while let Some(first) = pending.next() {
            let mut last = first;
            while pending.next_if_eq(&(last + 1)).is_some() {
                last += 1;
            }
            if !range.is_empty() {
                range.push(',');
            }
            use std::fmt::Write as _;
            if first == last {
                write!(range, "{first}").expect("writing to a String");
            } else {
                write!(range, "{first}-{last}").expect("writing to a String");
            }
        }
        let index = target.pages().len();
        target
            .pages_mut()
            .copy_pages_from_document(source, &range, index)
            .map_err(engine_error)?;
    }
    Ok(())
}

fn rotate(document: &mut PdfDocument<'_>, turns: u8, flag: &AtomicBool) -> Result<(), ReaderError> {
    if turns == 0 {
        return Ok(());
    }
    use PdfPageRenderRotation::*;
    let options = [None, Degrees90, Degrees180, Degrees270];
    for index in 0..document.pages().len() {
        cancelled(flag)?;
        let mut page = document.pages().get(index).map_err(engine_error)?;
        let before = page.rotation().map_err(engine_error)?;
        let start = options
            .iter()
            .position(|&angle| angle == before)
            .expect("rotation enum");
        page.set_rotation(options[(start + usize::from(turns)) % 4]);
    }
    Ok(())
}

impl PdfiumEngine<'_> {
    pub fn organize_pdf(&mut self, request: OrganizeRequest) -> Result<Vec<PathBuf>, ReaderError> {
        let flag = &request.cancelled;
        cancelled(flag)?;
        if !self.legacy_pdf {
            return Err(error("Abre un documento PDF para organizar sus páginas."));
        }
        if request.rotation > 3
            || request.attachments.len() > MAX_ATTACHMENTS
            || (request.mode == OrganizeMode::Merge) == request.attachments.is_empty()
        {
            return Err(error(
                "La rotación o los documentos seleccionados no son válidos.",
            ));
        }
        let _lock = self
            .mark_store
            .as_deref()
            .map(crate::annotations::lock)
            .transpose()?;
        self.refresh_marks()?;
        let source = self
            .source
            .as_deref()
            .ok_or_else(|| error("Falta el PDF de origen."))?;
        let identity =
            fingerprint(source).ok_or_else(|| error("No se pudo consultar el PDF de origen."))?;
        if self.prepared_signature.as_deref() != Some(format!("pdf:{identity:016x}").as_str()) {
            return Err(error(
                "El PDF cambió en disco. Recárgalo antes de exportar.",
            ));
        }
        let original = self.document()?;
        allow_pages(original)?;
        let groups = export_groups(
            request.mode,
            &request.ranges,
            original.pages().len() as usize,
            request.explicit_pages.as_deref(),
        )?;
        let paths = output_paths(&request.output, groups.len())?;
        let mut written = Vec::with_capacity(groups.len());
        let result = (|| {
            for (order, path) in groups.iter().zip(&paths) {
                cancelled(flag)?;
                let mut output = self.pdfium.create_new_pdf().map_err(engine_error)?;
                copy_order(&mut output, original, order, flag)?;
                for attachment in &request.attachments {
                    cancelled(flag)?;
                    if !matches!(Format::detect(attachment), Ok(Format::Pdf)) {
                        return Err(error("Solo se pueden combinar documentos PDF."));
                    }
                    let identity = fingerprint(attachment)
                        .ok_or_else(|| error("No se pudo consultar un PDF para combinar."))?;
                    let attached = self
                        .pdfium
                        .load_pdf_from_file(attachment, None)
                        .map_err(map_open_error)?;
                    allow_pages(&attached)?;
                    let count = attached.pages().len() as usize;
                    if count == 0 || count.saturating_add(output.pages().len() as usize) > MAX_PAGES
                    {
                        return Err(error("El resultado debe tener entre 1 y 50 000 páginas."));
                    }
                    let append: Vec<_> = (1..=count).collect();
                    copy_order(&mut output, &attached, &append, flag)?;
                    if fingerprint(attachment) != Some(identity) {
                        return Err(error(
                            "Un PDF cambió durante la combinación. Vuelve a intentarlo.",
                        ));
                    }
                }
                rotate(&mut output, request.rotation, flag)?;
                cancelled(flag)?;
                atomic_write_new(path, |file| {
                    output.save_to_writer(file).map_err(io::Error::other)?;
                    if fingerprint(source) != Some(identity) {
                        return Err(io::Error::other(
                            "El PDF cambió en disco. Recárgalo antes de exportar.",
                        ));
                    }
                    if flag.load(Ordering::Relaxed) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Exportación cancelada.",
                        ));
                    }
                    Ok(())
                })
                .map_err(|cause| {
                    error("No se pudo guardar la copia PDF.").with_details(cause.to_string())
                })?;
                written.push(path.to_owned());
            }
            Ok(())
        })();
        if let Err(cause) = result {
            if written.is_empty() {
                return Err(cause);
            }
            let copies = written
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("\n");
            return Err(error(
                "La exportación se interrumpió. Se conservaron las copias ya guardadas.",
            )
            .with_details(format!("{cause}\n{copies}")));
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_keep_page_order_and_validate_distinct_operations() {
        assert_eq!(
            export_groups(OrganizeMode::Extract, "3,1-2,1", 3, None).unwrap(),
            [vec![3, 1, 2, 1]]
        );
        assert_eq!(
            export_groups(OrganizeMode::Split, "1-2;4,3", 4, None).unwrap(),
            [vec![1, 2], vec![4, 3]]
        );
        assert_eq!(
            export_groups(OrganizeMode::Reorder, "2-3,1", 3, None).unwrap(),
            [vec![2, 3, 1]]
        );
        assert_eq!(
            export_groups(OrganizeMode::Remove, "1,3-4", 5, None).unwrap(),
            [vec![2, 5]]
        );
        assert!(export_groups(OrganizeMode::Remove, "1-3", 3, None).is_err());
        assert!(export_groups(OrganizeMode::Reorder, "2,2,1", 3, None).is_err());
        assert!(export_groups(OrganizeMode::Split, "1-3", 3, None).is_err());
        for invalid in ["", "2-1", "0", "4", "2,", "2-3-1"] {
            assert!(export_groups(OrganizeMode::Extract, invalid, 3, None).is_err());
        }
    }
}
