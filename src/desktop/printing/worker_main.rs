//! Isolated print worker subprocess (`crabpdf --print-worker`).
//!
//! Runs in a dedicated OS process so PDFium initialization, document composition,
//! bounded banded rasterization, and printer-driver/spooler calls never block or
//! crash the interactive reader process. (Note: this is process isolation, NOT
//! an OS security sandbox.)

use super::jobs::{
    SupervisorToWorker, WorkerStartRequest, WorkerToSupervisor, decode_ipc_line, encode_ipc_line,
};
use super::{PrintTransport, os_transport};
use crabpdf_application::printing::{ExecutionBackend, PrintJobState};
use crabpdf_runtime::pdfium::bind_pdfium;
use crabpdf_runtime::printing::{
    CancelToken, MemoryBudget, compose_vector_pdf, render_plan_to_raster_files,
};
use crabpdf_runtime::source::fingerprint;
use std::{
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

fn emit(out: &Arc<Mutex<io::Stdout>>, event: &WorkerToSupervisor) {
    if let Ok(line) = encode_ipc_line(event)
        && let Ok(mut guard) = out.lock()
    {
        let _ = writeln!(guard, "{line}");
        let _ = guard.flush();
    }
}

/// Entrypoint invoked when CrabPDF starts with `--print-worker`.
pub fn run_worker_process() -> i32 {
    let stdout = Arc::new(Mutex::new(io::stdout()));
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();

    let Some(Ok(first_line)) = lines.next() else {
        return 1;
    };
    let request = match decode_ipc_line::<SupervisorToWorker>(&first_line) {
        Ok(SupervisorToWorker::Start(req)) => *req,
        Ok(SupervisorToWorker::Cancel) => {
            emit(
                &stdout,
                &WorkerToSupervisor::Finished {
                    state: PrintJobState::Cancelled,
                    message: "Trabajo cancelado antes de iniciar.".into(),
                    os_job_id: None,
                },
            );
            return 0;
        }
        Err(error) => {
            emit(
                &stdout,
                &WorkerToSupervisor::Finished {
                    state: PrintJobState::Failed,
                    message: format!("Solicitud de impresión inválida: {error}"),
                    os_job_id: None,
                },
            );
            return 2;
        }
    };

    // Background listener on stdin for asynchronous cancellation messages while printing.
    let cancel = CancelToken::new();
    let cancel_listener = cancel.clone();
    std::thread::Builder::new()
        .name("crabpdf-print-worker-ipc".into())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                match line {
                    Ok(text) => {
                        if matches!(
                            decode_ipc_line::<SupervisorToWorker>(&text),
                            Ok(SupervisorToWorker::Cancel)
                        ) {
                            cancel_listener.cancel();
                            break;
                        }
                    }
                    Err(_) => {
                        // Parent supervisor closed pipe: cancel cleanly.
                        cancel_listener.cancel();
                        break;
                    }
                }
            }
        })
        .ok();

    let transport = os_transport();
    let exit_code = execute_print_request(&request, transport.as_ref(), &cancel, |ev| {
        emit(&stdout, &ev)
    });

    // Clean up temporary snapshot if owned by this worker job.
    if request.is_temporary_snapshot {
        let _ = fs::remove_file(&request.snapshot_path);
        if let Some(parent) = request.snapshot_path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
    exit_code
}

/// Core print execution pipeline shared by `--print-worker`, CLI printing, and simulated backend tests.
pub fn execute_print_request(
    request: &WorkerStartRequest,
    transport: &dyn PrintTransport,
    cancel: &CancelToken,
    mut emit_event: impl FnMut(WorkerToSupervisor),
) -> i32 {
    let started = Instant::now();
    emit_event(WorkerToSupervisor::State {
        state: PrintJobState::Preparing,
        detail: "Verificando documento y preparando el plan…".into(),
    });

    if cancel.is_cancelled() {
        emit_event(WorkerToSupervisor::Finished {
            state: PrintJobState::Cancelled,
            message: "Impresión cancelada.".into(),
            os_job_id: None,
        });
        return 0;
    }

    if let Some(expected) = request.expected_fingerprint
        && fingerprint(&request.snapshot_path) != Some(expected)
    {
        emit_event(WorkerToSupervisor::Finished {
            state: PrintJobState::Failed,
            message: "El documento cambió en disco antes de iniciar la impresión.".into(),
            os_job_id: None,
        });
        return 1;
    }

    let work_dir = request.work_dir.join(format!("job-{}", request.job_id));
    let _cleanup = WorkDirGuard(work_dir.clone());

    match request.plan.backend {
        ExecutionBackend::VectorDirectPdf => {
            let prepare_ms = started.elapsed().as_millis() as u64;
            emit_event(WorkerToSupervisor::State {
                state: PrintJobState::Submitting,
                detail: "Enviando PDF vectorial directamente a la cola…".into(),
            });
            let first_submit_ms = Some(started.elapsed().as_millis() as u64);
            let mut progress_cb = |current: usize, total: usize| {
                emit_event(WorkerToSupervisor::Progress {
                    current,
                    total,
                    detail: format!("Enviando página {current} de {total}…"),
                });
            };
            match transport.submit_pdf(
                &request.snapshot_path,
                &request.plan,
                &cancel.shared(),
                &mut progress_cb,
            ) {
                Ok((true, os_job_id)) => {
                    if let Some(id) = &os_job_id {
                        emit_event(WorkerToSupervisor::OsJobId {
                            os_job_id: id.clone(),
                        });
                    }
                    emit_event(WorkerToSupervisor::Metrics {
                        prepare_ms,
                        first_submit_ms,
                        total_ms: started.elapsed().as_millis() as u64,
                        peak_band_bytes: 0,
                        temp_bytes: 0,
                    });
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::AcceptedBySpooler,
                        message: "Trabajo aceptado por la cola de impresión (vectorial directo)."
                            .into(),
                        os_job_id,
                    });
                    0
                }
                Ok((false, os_job_id)) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Cancelled,
                        message: "Impresión cancelada.".into(),
                        os_job_id,
                    });
                    0
                }
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    1
                }
            }
        }
        ExecutionBackend::VectorComposedPdf | ExecutionBackend::SavePdf => {
            let pdfium = match bind_pdfium() {
                Ok(p) => p,
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    return 1;
                }
            };
            let source = match pdfium.load_pdf_from_file(&request.snapshot_path, None) {
                Ok(doc) => doc,
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: format!("No se pudo abrir la instantánea PDF: {error}"),
                        os_job_id: None,
                    });
                    return 1;
                }
            };
            let output_pdf = if request.plan.backend == ExecutionBackend::SavePdf {
                let Some(dest) = request.save_pdf_output.clone() else {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: "Falta la ruta de destino para Guardar como PDF.".into(),
                        os_job_id: None,
                    });
                    return 1;
                };
                dest
            } else {
                if let Err(e) = fs::create_dir_all(&work_dir) {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: format!("No se pudo preparar la carpeta temporal: {e}"),
                        os_job_id: None,
                    });
                    return 1;
                }
                work_dir.join("composed.pdf")
            };

            emit_event(WorkerToSupervisor::State {
                state: PrintJobState::Rendering,
                detail: "Componiendo hojas vectoriales…".into(),
            });
            if let Err(error) = compose_vector_pdf(
                &pdfium,
                &source,
                &request.plan,
                &output_pdf,
                cancel,
                |cur, tot| {
                    emit_event(WorkerToSupervisor::Progress {
                        current: cur,
                        total: tot,
                        detail: format!("Componiendo cara {cur} de {tot}…"),
                    });
                },
            ) {
                let state = if cancel.is_cancelled() {
                    PrintJobState::Cancelled
                } else {
                    PrintJobState::Failed
                };
                emit_event(WorkerToSupervisor::Finished {
                    state,
                    message: error.to_string(),
                    os_job_id: None,
                });
                return i32::from(state == PrintJobState::Failed);
            }
            drop(source);
            let prepare_ms = started.elapsed().as_millis() as u64;
            let temp_bytes = fs::metadata(&output_pdf).map_or(0, |m| m.len());

            if request.plan.backend == ExecutionBackend::SavePdf {
                emit_event(WorkerToSupervisor::Metrics {
                    prepare_ms,
                    first_submit_ms: Some(prepare_ms),
                    total_ms: started.elapsed().as_millis() as u64,
                    peak_band_bytes: 0,
                    temp_bytes,
                });
                emit_event(WorkerToSupervisor::Finished {
                    state: PrintJobState::Completed,
                    message: format!("PDF guardado en {}", output_pdf.display()),
                    os_job_id: None,
                });
                return 0;
            }

            emit_event(WorkerToSupervisor::State {
                state: PrintJobState::Submitting,
                detail: "Enviando PDF compuesto a la cola del sistema…".into(),
            });
            let first_submit_ms = Some(started.elapsed().as_millis() as u64);
            let mut progress_cb = |current: usize, total: usize| {
                emit_event(WorkerToSupervisor::Progress {
                    current,
                    total,
                    detail: format!("Enviando hoja {current} de {total}…"),
                });
            };
            match transport.submit_pdf(
                &output_pdf,
                &request.plan,
                &cancel.shared(),
                &mut progress_cb,
            ) {
                Ok((true, os_job_id)) => {
                    if let Some(id) = &os_job_id {
                        emit_event(WorkerToSupervisor::OsJobId {
                            os_job_id: id.clone(),
                        });
                    }
                    emit_event(WorkerToSupervisor::Metrics {
                        prepare_ms,
                        first_submit_ms,
                        total_ms: started.elapsed().as_millis() as u64,
                        peak_band_bytes: 0,
                        temp_bytes,
                    });
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::AcceptedBySpooler,
                        message: "Trabajo aceptado por la cola de impresión (vectorial compuesto)."
                            .into(),
                        os_job_id,
                    });
                    0
                }
                Ok((false, os_job_id)) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Cancelled,
                        message: "Impresión cancelada.".into(),
                        os_job_id,
                    });
                    0
                }
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    1
                }
            }
        }
        ExecutionBackend::RasterBanded => {
            let pdfium = match bind_pdfium() {
                Ok(p) => p,
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    return 1;
                }
            };
            let source = match pdfium.load_pdf_from_file(&request.snapshot_path, None) {
                Ok(doc) => doc,
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: format!("No se pudo abrir la instantánea PDF: {error}"),
                        os_job_id: None,
                    });
                    return 1;
                }
            };
            emit_event(WorkerToSupervisor::State {
                state: PrintJobState::Rendering,
                detail: "Rasterizando hojas por franjas con memoria acotada…".into(),
            });
            let raster_dir = work_dir.join("raster");
            let budget = MemoryBudget::for_current_platform();
            let (files, peak) = match render_plan_to_raster_files(
                &source,
                &request.plan,
                &raster_dir,
                budget,
                cancel,
                |cur, tot| {
                    emit_event(WorkerToSupervisor::Progress {
                        current: cur,
                        total: tot,
                        detail: format!("Rasterizando cara {cur} de {tot}…"),
                    });
                },
            ) {
                Ok(res) => res,
                Err(error) => {
                    let state = if cancel.is_cancelled() {
                        PrintJobState::Cancelled
                    } else {
                        PrintJobState::Failed
                    };
                    emit_event(WorkerToSupervisor::Finished {
                        state,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    return i32::from(state == PrintJobState::Failed);
                }
            };
            let peak_band_bytes = peak;
            let temp_bytes: u64 = files
                .iter()
                .map(|p| fs::metadata(p).map_or(0, |m| m.len()))
                .sum();
            drop(source);

            let prepare_ms = started.elapsed().as_millis() as u64;
            emit_event(WorkerToSupervisor::State {
                state: PrintJobState::Submitting,
                detail: "Enviando caras rasterizadas al spooler…".into(),
            });
            let first_submit_ms = Some(started.elapsed().as_millis() as u64);
            let mut progress_cb = |current: usize, total: usize| {
                emit_event(WorkerToSupervisor::Progress {
                    current,
                    total,
                    detail: format!("Enviando cara {current} de {total}…"),
                });
            };
            match transport.submit_raster_files(
                &files,
                &request.plan,
                &cancel.shared(),
                &mut progress_cb,
            ) {
                Ok((true, os_job_id)) => {
                    if let Some(id) = &os_job_id {
                        emit_event(WorkerToSupervisor::OsJobId {
                            os_job_id: id.clone(),
                        });
                    }
                    emit_event(WorkerToSupervisor::Metrics {
                        prepare_ms,
                        first_submit_ms,
                        total_ms: started.elapsed().as_millis() as u64,
                        peak_band_bytes,
                        temp_bytes,
                    });
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::AcceptedBySpooler,
                        message:
                            "Trabajo aceptado por la cola de impresión (rasterizado por franjas)."
                                .into(),
                        os_job_id,
                    });
                    0
                }
                Ok((false, os_job_id)) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Cancelled,
                        message: "Impresión cancelada.".into(),
                        os_job_id,
                    });
                    0
                }
                Err(error) => {
                    emit_event(WorkerToSupervisor::Finished {
                        state: PrintJobState::Failed,
                        message: error.to_string(),
                        os_job_id: None,
                    });
                    1
                }
            }
        }
    }
}

struct WorkDirGuard(PathBuf);

impl Drop for WorkDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
