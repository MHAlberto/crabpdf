//! Print job descriptors, bounded IPC protocol, and explicit job state management.
use crabpdf_application::printing::{PrintJobState, PrintPlan};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Maximum JSON line size accepted over stdin/stdout IPC with `--print-worker`.
pub const MAX_IPC_LINE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkerStartRequest {
    pub job_id: u64,
    pub snapshot_path: PathBuf,
    pub is_temporary_snapshot: bool,
    pub expected_fingerprint: Option<u64>,
    pub document_title: String,
    pub plan: PrintPlan,
    /// Destination path when `plan.backend == ExecutionBackend::SavePdf`.
    pub save_pdf_output: Option<PathBuf>,
    /// Data directory for bounded temporary work files inside the worker.
    pub work_dir: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SupervisorToWorker {
    Start(Box<WorkerStartRequest>),
    Cancel,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerToSupervisor {
    State {
        state: PrintJobState,
        detail: String,
    },
    Progress {
        current: usize,
        total: usize,
        detail: String,
    },
    OsJobId {
        os_job_id: String,
    },
    Metrics {
        prepare_ms: u64,
        first_submit_ms: Option<u64>,
        total_ms: u64,
        peak_band_bytes: usize,
        temp_bytes: u64,
    },
    Finished {
        state: PrintJobState,
        message: String,
        os_job_id: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct PrintJobStatus {
    pub job_id: u64,
    pub state: PrintJobState,
    pub progress_current: usize,
    pub progress_total: usize,
    pub detail: String,
    pub os_job_id: Option<String>,
    pub printer_name: String,
    pub peak_band_bytes: usize,
    pub total_ms: u64,
}

impl PrintJobStatus {
    pub fn new(job_id: u64, printer_name: String, total: usize) -> Self {
        Self {
            job_id,
            state: PrintJobState::Queued,
            progress_current: 0,
            progress_total: total,
            detail: PrintJobState::Queued.label().to_owned(),
            os_job_id: None,
            printer_name,
            peak_band_bytes: 0,
            total_ms: 0,
        }
    }

    pub fn apply_event(&mut self, event: WorkerToSupervisor) {
        match event {
            WorkerToSupervisor::State { state, detail } => {
                let _ = self.state.transition(state);
                if !detail.is_empty() {
                    self.detail = detail;
                } else {
                    self.detail = self.state.label().to_owned();
                }
            }
            WorkerToSupervisor::Progress {
                current,
                total,
                detail,
            } => {
                self.progress_current = current;
                self.progress_total = total;
                if !detail.is_empty() {
                    self.detail = detail;
                }
            }
            WorkerToSupervisor::OsJobId { os_job_id } => {
                self.os_job_id = Some(os_job_id);
            }
            WorkerToSupervisor::Metrics {
                peak_band_bytes,
                total_ms,
                ..
            } => {
                self.peak_band_bytes = self.peak_band_bytes.max(peak_band_bytes);
                self.total_ms = total_ms;
            }
            WorkerToSupervisor::Finished {
                state,
                message,
                os_job_id,
            } => {
                if os_job_id.is_some() {
                    self.os_job_id = os_job_id;
                }
                if !self.state.is_terminal() {
                    let _ = self.state.transition(state);
                }
                self.detail = message;
            }
        }
    }
}

/// Validates and serializes a single JSON-lines IPC message within `MAX_IPC_LINE_BYTES`.
pub fn encode_ipc_line<T: Serialize>(value: &T) -> std::io::Result<String> {
    let json = serde_json::to_string(value).map_err(std::io::Error::other)?;
    if json.len() > MAX_IPC_LINE_BYTES {
        return Err(std::io::Error::other(
            "El mensaje IPC de impresión supera el límite permitido.",
        ));
    }
    Ok(json)
}

/// Parses a single bounded JSON-lines IPC message without allocating unbounded input.
pub fn decode_ipc_line<T: for<'de> Deserialize<'de>>(line: &str) -> std::io::Result<T> {
    if line.len() > MAX_IPC_LINE_BYTES {
        return Err(std::io::Error::other(
            "Mensaje IPC recibido supera el límite permitido.",
        ));
    }
    serde_json::from_str(line).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_status_tracks_full_lifecycle_and_os_job_id() {
        let mut status = PrintJobStatus::new(7, "Office".into(), 4);
        assert_eq!(status.state, PrintJobState::Queued);
        status.apply_event(WorkerToSupervisor::State {
            state: PrintJobState::Preparing,
            detail: "Preparando…".into(),
        });
        status.apply_event(WorkerToSupervisor::State {
            state: PrintJobState::Rendering,
            detail: "Renderizando…".into(),
        });
        status.apply_event(WorkerToSupervisor::Progress {
            current: 2,
            total: 4,
            detail: "Hoja 2 de 4".into(),
        });
        status.apply_event(WorkerToSupervisor::State {
            state: PrintJobState::Submitting,
            detail: "Enviando…".into(),
        });
        status.apply_event(WorkerToSupervisor::OsJobId {
            os_job_id: "Office-42".into(),
        });
        status.apply_event(WorkerToSupervisor::Finished {
            state: PrintJobState::AcceptedBySpooler,
            message: "Aceptado por la cola.".into(),
            os_job_id: None,
        });
        assert_eq!(status.state, PrintJobState::AcceptedBySpooler);
        assert_eq!(status.os_job_id.as_deref(), Some("Office-42"));
        assert_eq!(status.progress_current, 2);
    }
}
