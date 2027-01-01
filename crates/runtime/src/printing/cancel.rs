//! Cooperative cancellation tokens and preview generation guards.
use crate::document::{ErrorKind, ReaderError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_shared(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }

    pub fn shared(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<(), ReaderError> {
        if self.is_cancelled() {
            Err(ReaderError::new(
                ErrorKind::File,
                "Trabajo de impresión cancelado.",
            ))
        } else {
            Ok(())
        }
    }
}

/// Monotonic generation tracker used to drop obsolete print-preview requests immediately.
#[derive(Clone, Debug, Default)]
pub struct PreviewGeneration {
    current: Arc<AtomicU64>,
}

impl PreviewGeneration {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance(&self) -> u64 {
        self.current.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn current(&self) -> u64 {
        self.current.load(Ordering::Acquire)
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.current() == generation
    }
}
