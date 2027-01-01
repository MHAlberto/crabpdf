//! Isolated print job supervisor: spawns `crabpdf --print-worker`, exchanges bounded IPC,
//! propagates cancellation (IPC + OS spooler cancel + hard timeout kill), and never blocks the UI.
use super::jobs::{
    PrintJobStatus, SupervisorToWorker, WorkerStartRequest, WorkerToSupervisor, decode_ipc_line,
    encode_ipc_line,
};
use crabpdf_application::printing::PrintJobState;
use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Active print job supervised in an isolated subprocess (`crabpdf --print-worker`).
pub struct SupervisedPrintJob {
    pub status: PrintJobStatus,
    events: mpsc::Receiver<WorkerToSupervisor>,
    cancel_tx: Arc<Mutex<Option<ChildStdin>>>,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl SupervisedPrintJob {
    pub fn spawn(
        request: WorkerStartRequest,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let exe = env::current_exe()?;
        let mut command = Command::new(exe);
        command
            .arg("--print-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().ok_or_else(|| {
            io::Error::other("No se pudo abrir el canal de entrada del proceso de impresión.")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            io::Error::other("No se pudo abrir el canal de salida del proceso de impresión.")
        })?;

        let start_line = encode_ipc_line(&SupervisorToWorker::Start(Box::new(request.clone())))?;
        writeln!(stdin, "{start_line}")?;
        stdin.flush()?;

        let (tx, rx) = mpsc::channel();
        let cancel_tx = Arc::new(Mutex::new(Some(stdin)));
        let cancelled = Arc::new(AtomicBool::new(false));
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let child_monitor = Arc::clone(&child_slot);
        let cancel_flag = Arc::clone(&cancelled);
        let repaint = Arc::new(repaint);

        thread::Builder::new()
            .name("crabpdf-print-supervisor".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                let mut saw_terminal = false;
                for line in reader.lines() {
                    match line {
                        Ok(text) => {
                            if let Ok(event) = decode_ipc_line::<WorkerToSupervisor>(&text) {
                                if matches!(event, WorkerToSupervisor::Finished { .. }) {
                                    saw_terminal = true;
                                }
                                let _ = tx.send(event);
                                repaint();
                            }
                        }
                        Err(_) => break,
                    }
                }
                let exit_ok = if let Ok(mut guard) = child_monitor.lock()
                    && let Some(mut process) = guard.take()
                {
                    process.wait().is_ok_and(|s| s.success())
                } else {
                    false
                };
                if !saw_terminal {
                    let state = if cancel_flag.load(Ordering::Acquire) {
                        PrintJobState::Cancelled
                    } else if exit_ok {
                        PrintJobState::Unknown
                    } else {
                        PrintJobState::Failed
                    };
                    let message = match state {
                        PrintJobState::Cancelled => "Impresión cancelada.".into(),
                        PrintJobState::Unknown => {
                            "El proceso auxiliar finalizó sin confirmación final del spooler."
                                .into()
                        }
                        _ => {
                            "El proceso auxiliar de impresión se detuvo de forma inesperada.".into()
                        }
                    };
                    let _ = tx.send(WorkerToSupervisor::Finished {
                        state,
                        message,
                        os_job_id: None,
                    });
                    repaint();
                }
            })?;

        Ok(Self {
            status: PrintJobStatus::new(
                request.job_id,
                request.plan.printer_name.clone(),
                request.plan.total_faces,
            ),
            events: rx,
            cancel_tx,
            cancelled,
            child: child_slot,
        })
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            self.status.apply_event(event);
            changed = true;
        }
        changed
    }

    pub fn cancel(&mut self) {
        if self.status.state.is_terminal() {
            return;
        }
        self.cancelled.store(true, Ordering::SeqCst);
        let _ = self.status.state.transition(PrintJobState::Cancelling);
        self.status.detail = PrintJobState::Cancelling.label().to_owned();

        // 1. Cooperative IPC cancellation over stdin.
        if let Ok(mut guard) = self.cancel_tx.lock()
            && let Some(stdin) = guard.as_mut()
            && let Ok(line) = encode_ipc_line(&SupervisorToWorker::Cancel)
        {
            let _ = writeln!(stdin, "{line}");
            let _ = stdin.flush();
        }
        // 2. Cancel already-accepted OS spooler job if we hold its system ID.
        if let Some(os_job_id) = &self.status.os_job_id {
            let _ = super::os_transport().cancel_os_job(os_job_id);
        }
        // 3. Watchdog killer: if a hung printer driver ignores cooperative cancellation > 5s, kill subprocess.
        let child = Arc::clone(&self.child);
        let _ = thread::Builder::new()
            .name("crabpdf-print-cancel-watchdog".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    if let Ok(mut guard) = child.lock() {
                        match guard.as_mut() {
                            None => return,
                            Some(proc_handle) => {
                                if matches!(proc_handle.try_wait(), Ok(Some(_))) {
                                    *guard = None;
                                    return;
                                }
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                if let Ok(mut guard) = child.lock()
                    && let Some(mut proc_handle) = guard.take()
                {
                    let _ = proc_handle.kill();
                    let _ = proc_handle.wait();
                }
            });
    }

    pub fn is_active(&self) -> bool {
        self.status.state.is_active()
    }
}

impl Drop for SupervisedPrintJob {
    fn drop(&mut self) {
        if self.is_active() {
            self.cancel();
        }
        // Close stdin so the worker receives EOF immediately even if the reader exits.
        if let Ok(mut guard) = self.cancel_tx.lock() {
            guard.take();
        }
    }
}
