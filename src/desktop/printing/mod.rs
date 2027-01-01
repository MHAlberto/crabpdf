//! Desktop print orchestration: OS capability discovery, isolated print worker supervisor,
//! CLI printing, and transport abstraction for simulated backend testing.

pub mod jobs;
#[cfg(unix)]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod supervisor;
#[cfg(windows)]
pub mod windows;
pub mod worker_main;

use crabpdf_application::printing::{
    DocumentPrintSource, PrintJobState, PrintPlan, PrintSettings, PrinterCapabilities,
};
use crabpdf_runtime::pdfium::bind_pdfium;
use crabpdf_runtime::printing::{CancelToken, PrintSnapshot, cleanup_stale_print_dirs};
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

pub use jobs::{PrintJobStatus, WorkerStartRequest, WorkerToSupervisor};
pub use supervisor::SupervisedPrintJob;
pub use worker_main::{execute_print_request, run_worker_process};

/// Abstraction over OS spooler submission so automated tests can inject simulated
/// offline printers, stuck drivers, disk-full failures, and cancellation checkpoints.
pub trait PrintTransport: Send + Sync {
    fn submit_pdf(
        &self,
        path: &Path,
        plan: &PrintPlan,
        cancelled: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> io::Result<(bool, Option<String>)>;

    fn submit_raster_files(
        &self,
        files: &[PathBuf],
        plan: &PrintPlan,
        cancelled: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> io::Result<(bool, Option<String>)>;

    fn cancel_os_job(&self, os_job_id: &str) -> io::Result<()>;
}

struct OsPrintTransport;

impl PrintTransport for OsPrintTransport {
    fn submit_pdf(
        &self,
        path: &Path,
        plan: &PrintPlan,
        cancelled: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> io::Result<(bool, Option<String>)> {
        #[cfg(windows)]
        {
            windows::submit_pdf(path, plan, cancelled, on_progress)
        }
        #[cfg(target_os = "macos")]
        {
            macos::submit_pdf(path, plan, cancelled, on_progress)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::submit_pdf(path, plan, cancelled, on_progress)
        }
    }

    fn submit_raster_files(
        &self,
        files: &[PathBuf],
        plan: &PrintPlan,
        cancelled: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> io::Result<(bool, Option<String>)> {
        #[cfg(windows)]
        {
            windows::submit_raster_files(files, plan, cancelled, on_progress)
        }
        #[cfg(target_os = "macos")]
        {
            macos::submit_raster_files(files, plan, cancelled, on_progress)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::submit_raster_files(files, plan, cancelled, on_progress)
        }
    }

    fn cancel_os_job(&self, os_job_id: &str) -> io::Result<()> {
        #[cfg(windows)]
        {
            windows::cancel_os_job(os_job_id)
        }
        #[cfg(target_os = "macos")]
        {
            macos::cancel_os_job(os_job_id)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::cancel_os_job(os_job_id)
        }
    }
}

pub fn os_transport() -> Box<dyn PrintTransport> {
    Box::new(OsPrintTransport)
}

/// Discovers all system printers plus CrabPDF's virtual "Guardar como PDF" target.
pub fn discover_printers() -> io::Result<Vec<PrinterCapabilities>> {
    #[cfg(windows)]
    let mut printers = windows::discover_printers()?;
    #[cfg(target_os = "macos")]
    let mut printers = macos::discover_printers()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut printers = linux::discover_printers()?;

    printers.push(PrinterCapabilities::save_as_pdf());
    Ok(printers)
}

/// Queries detailed real hardware capabilities for a specific printer (or Save-as-PDF).
pub fn query_capabilities(printer_name: &str) -> io::Result<PrinterCapabilities> {
    let save_pdf = PrinterCapabilities::save_as_pdf();
    if printer_name == save_pdf.printer_name {
        return Ok(save_pdf);
    }
    #[cfg(windows)]
    {
        windows::query_capabilities(printer_name)
    }
    #[cfg(target_os = "macos")]
    {
        macos::query_capabilities(printer_name)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::query_capabilities(printer_name)
    }
}

/// Runs headless CLI printing (`--print-to` / `--print-to-default` / `--print-settings`).
pub fn run_cli_print(
    files: &[PathBuf],
    printer: Option<&str>,
    settings_raw: Option<&str>,
    data_dir: &Path,
) -> Result<(), String> {
    if files.is_empty() {
        return Err(
            "Indica al menos un documento para imprimir desde la línea de comandos.".into(),
        );
    }
    let _ = cleanup_stale_print_dirs(data_dir, Duration::from_secs(3600));
    let mut base_settings = PrintSettings::default();
    if let Some(name) = printer {
        base_settings.printer_name = name.to_owned();
    }
    if let Some(raw) = settings_raw {
        crabpdf_application::printing::parse_cli_print_settings(raw, &mut base_settings)?;
    }
    let capabilities = query_capabilities(&base_settings.printer_name)
        .map_err(|e| format!("No se pudo consultar la impresora: {e}"))?;
    let pdfium = bind_pdfium().map_err(|e| e.to_string())?;
    let transport = os_transport();

    for (idx, file) in files.iter().enumerate() {
        let mut engine = crabpdf_runtime::pdfium::PdfiumEngine::with_data_directory(
            &pdfium,
            data_dir.to_path_buf(),
        );
        engine
            .open_with_password(file, None)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let info = engine
            .print_source_info()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if info.permission == crabpdf_runtime::pdfium::export::PrintPermission::Denied {
            return Err(format!(
                "{}: este PDF prohíbe la impresión según sus permisos.",
                file.display()
            ));
        }
        let source = DocumentPrintSource {
            document_id: (idx + 1) as u64,
            revision: info.revision,
            page_sizes_pt: &info.page_sizes,
            current_page: 0,
            has_unsaved_marks: info.has_unsaved_marks,
            is_native_pdf: info.is_native_pdf,
        };
        let plan = PrintPlan::build(&source, &base_settings, &capabilities)?;
        let snapshot = if info.has_unsaved_marks || !info.is_native_pdf {
            let id = getrandom::u64().map_err(|e| e.to_string())?;
            let snap = PrintSnapshot::create_temporary(data_dir, &format!("cli-{id:016x}"))
                .map_err(|e| e.to_string())?;
            let cancel = CancelToken::new();
            engine
                .export_print_snapshot(snap.path(), &cancel)
                .map_err(|e| e.to_string())?;
            snap
        } else {
            PrintSnapshot::direct(info.source_path)
        };
        let is_temp = matches!(snapshot, PrintSnapshot::TemporaryCopy { .. });
        let expected_fp = match &snapshot {
            PrintSnapshot::DirectSource {
                expected_fingerprint,
                ..
            } => *expected_fingerprint,
            PrintSnapshot::TemporaryCopy { .. } => None,
        };
        let request = WorkerStartRequest {
            job_id: (idx + 1) as u64,
            snapshot_path: snapshot.into_kept_path(),
            is_temporary_snapshot: is_temp,
            expected_fingerprint: expected_fp,
            document_title: file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            plan,
            save_pdf_output: None,
            work_dir: data_dir.join("print-work"),
        };
        let cancel = CancelToken::new();
        let mut final_error: Option<String> = None;
        let code = execute_print_request(&request, transport.as_ref(), &cancel, |event| {
            if let WorkerToSupervisor::Finished { state, message, .. } = event
                && state == PrintJobState::Failed
            {
                final_error = Some(message);
            }
        });
        if is_temp {
            let _ = std::fs::remove_file(&request.snapshot_path);
            if let Some(parent) = request.snapshot_path.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
        }
        if code != 0 {
            return Err(final_error.unwrap_or_else(|| {
                format!("No se pudo completar la impresión de {}.", file.display())
            }));
        }
    }
    Ok(())
}

/// Legacy compatibility type kept for older helpers; cleans up temporary file on Drop.
pub struct TemporaryPdf {
    pub path: PathBuf,
}

impl TemporaryPdf {
    pub fn create(root: &Path) -> io::Result<Self> {
        let parent = root.join("print");
        std::fs::create_dir_all(&parent)?;
        let id = getrandom::u64().map_err(io::Error::other)?;
        let folder = parent.join(format!("{id:016x}"));
        std::fs::create_dir(&folder)?;
        Ok(Self {
            path: folder.join("CrabPDF.pdf"),
        })
    }
}

impl Drop for TemporaryPdf {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}
