//! macOS printing adapter built on top of system CUPS (`/usr/bin/lpstat`, `lpoptions`, `lp`, `cancel`).
#![cfg(target_os = "macos")]

use super::linux;
use crabpdf_application::printing::{PrintPlan, PrinterCapabilities};
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub fn discover_printers() -> io::Result<Vec<PrinterCapabilities>> {
    linux::discover_printers()
}

pub fn query_capabilities(printer_name: &str) -> io::Result<PrinterCapabilities> {
    linux::query_capabilities(printer_name)
}

pub fn submit_pdf(
    path: &Path,
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    linux::submit_pdf(path, plan, cancelled, on_progress)
}

pub fn submit_raster_files(
    files: &[PathBuf],
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    linux::submit_raster_files(files, plan, cancelled, on_progress)
}

pub fn cancel_os_job(os_job_id: &str) -> io::Result<()> {
    linux::cancel_os_job(os_job_id)
}
