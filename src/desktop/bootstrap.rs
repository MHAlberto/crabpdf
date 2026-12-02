//! The desktop composition root: resolve a profile once and wire runtime services.
use crate::{application::preferences::Preferences, document::ReaderError};
use crabpdf_runtime::{paths::AppPaths, storage::profile::ProfileSession, worker::PdfWorker};
use std::{path::PathBuf, sync::Arc};

pub struct DesktopServices {
    pub paths: AppPaths,
    pub preferences: Preferences,
    pub profile: ProfileSession,
    pub config_warning: Option<String>,
    pub worker: Option<PdfWorker>,
    pub worker_error: Option<ReaderError>,
}
impl DesktopServices {
    pub fn start(
        config: Option<PathBuf>,
        owns_existing_session: bool,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        #[cfg(windows)]
        let _ = std::thread::Builder::new()
            .name("crabpdf-update-cleanup".into())
            .spawn(super::downloads::clean_installer_downloads);
        let paths = AppPaths::from_environment(config.clone());
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
        let (profile, preferences, config_warning) =
            ProfileSession::open_for_window(config, Arc::clone(&repaint), owns_existing_session);
        let (worker, worker_error) =
            match PdfWorker::spawn_for_reader(move || repaint(), paths.clone()) {
                Ok(worker) => (Some(worker), None),
                Err(error) => (None, Some(error)),
            };
        Self {
            paths,
            preferences,
            profile,
            config_warning,
            worker,
            worker_error,
        }
    }
}
