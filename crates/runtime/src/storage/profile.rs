pub use crabpdf_application::preferences::{Preferences, Theme};
pub use crabpdf_application::{
    favorites::Favorite,
    profile::{LibraryEntry, StoredDocument},
};
use std::fs;
use std::io;
use std::io::{Read, Write};
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::JoinHandle;

const MAX_PROFILE_BYTES: u64 = 32 * 1024 * 1024;
const PROFILE_SIZE_ERROR: &str = "El perfil de CrabPDF supera el límite de 32 MiB.";

/// Serialized, locked profile I/O; models remain in application.
pub struct ProfileStore;
impl ProfileStore {
    /// Missing preferences are normal; corrupt/unreadable preferences are reported.
    pub fn load(path: &Path) -> Result<Preferences, String> {
        Ok(Self::read(path)?.unwrap_or_default())
    }

    fn read(path: &Path) -> Result<Option<Preferences>, String> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("No se pudieron leer las preferencias: {error}")),
        };
        if file
            .metadata()
            .is_ok_and(|metadata| metadata.len() > MAX_PROFILE_BYTES)
        {
            return Err(PROFILE_SIZE_ERROR.into());
        }
        let mut text = String::new();
        let bytes = file
            .take(MAX_PROFILE_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|error| format!("No se pudieron leer las preferencias: {error}"))?;
        if bytes as u64 > MAX_PROFILE_BYTES {
            return Err(PROFILE_SIZE_ERROR.into());
        }
        toml::from_str(&text)
            .map(Some)
            .map_err(|error| format!("Preferencias inválidas: {error}"))
    }

    pub fn save(preferences: &Preferences, path: &Path) -> Result<(), String> {
        let text = toml::to_string_pretty(preferences).map_err(|e| e.to_string())?;
        if text.len() as u64 > MAX_PROFILE_BYTES {
            return Err(PROFILE_SIZE_ERROR.into());
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        crate::fileops::atomic_write(path, |file| file.write_all(text.as_bytes()))
            .map_err(|e| format!("No se pudieron guardar las preferencias: {e}"))
    }

    /// Reconcile only fields changed by this window with the latest on-disk state.
    /// The adjacent file lock covers read, merge and atomic replacement across processes.
    pub fn save_merged(
        preferences: &Preferences,
        path: &Path,
        base: &Preferences,
    ) -> Result<Preferences, String> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let lock_path = path.with_extension("lock");
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_path)
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let disk = match Self::read(path)? {
            Some(disk) if preferences == base => return Ok(disk),
            disk => disk.unwrap_or_default(),
        };
        let merged = preferences.merge_over(base, disk);
        Self::save(&merged, path)?;
        Ok(merged)
    }
}

#[derive(Default)]
struct WriteQueue {
    pending: Option<Preferences>,
    stopping: bool,
}

/// Coalesces saves on a disk thread so fsync and another window's lock never block painting.
pub struct PreferenceWriter {
    queue: Arc<(Mutex<WriteQueue>, Condvar)>,
    results: mpsc::Receiver<Result<(), String>>,
    thread: Option<JoinHandle<()>>,
}

impl PreferenceWriter {
    pub fn start(
        path: PathBuf,
        mut base: Preferences,
        repaint: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let queue = Arc::new((Mutex::new(WriteQueue::default()), Condvar::new()));
        let background = Arc::clone(&queue);
        let (sender, results) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("crabpdf-preferences".into())
            .spawn(move || {
                let mut saved_once = false;
                loop {
                    let snapshot = {
                        let (mutex, wake) = &*background;
                        let mut state = match mutex.lock() {
                            Ok(state) => state,
                            Err(_) => return,
                        };
                        while state.pending.is_none() && !state.stopping {
                            state = match wake.wait(state) {
                                Ok(state) => state,
                                Err(_) => return,
                            };
                        }
                        if state.pending.is_none() && state.stopping {
                            return;
                        }
                        state.pending.take().expect("pending snapshot")
                    };
                    if saved_once && snapshot == base {
                        continue;
                    }
                    let result = ProfileStore::save_merged(&snapshot, &path, &base).map(|_| {
                        // Track this window's last snapshot, not the merged disk state.
                        // Otherwise its next save could delete another window's additions.
                        base = snapshot;
                    });
                    saved_once = result.is_ok();
                    let _ = sender.send(result);
                    repaint();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            queue,
            results,
            thread: Some(thread),
        })
    }

    pub fn request(&self, snapshot: Preferences) -> Result<(), String> {
        let (mutex, wake) = &*self.queue;
        mutex.lock().map_err(|e| e.to_string())?.pending = Some(snapshot);
        wake.notify_one();
        Ok(())
    }

    pub fn poll(&self) -> Option<Result<(), String>> {
        self.results.try_recv().ok()
    }

    pub fn finish(&mut self) -> Result<(), String> {
        let (mutex, wake) = &*self.queue;
        mutex.lock().map_err(|e| e.to_string())?.stopping = true;
        wake.notify_one();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| "Falló el hilo de preferencias.".to_owned())?;
        }
        let mut last = Ok(());
        while let Ok(result) = self.results.try_recv() {
            if result.is_err() {
                last = result;
            }
        }
        last
    }
}

impl Drop for PreferenceWriter {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// Owns one window's persistence baseline and asynchronous writer.
/// A failed thread start can be retried without falling back to disk I/O in a frame.
pub struct ProfileSession {
    path: Option<PathBuf>,
    base: Preferences,
    writer: Option<PreferenceWriter>,
    repaint: Arc<dyn Fn() + Send + Sync>,
}
impl ProfileSession {
    pub fn open(
        path: Option<PathBuf>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> (Self, Preferences, Option<String>) {
        Self::open_for_window(path, repaint, true)
    }

    pub fn open_for_window(
        path: Option<PathBuf>,
        repaint: Arc<dyn Fn() + Send + Sync>,
        owns_existing_session: bool,
    ) -> (Self, Preferences, Option<String>) {
        let (preferences, mut warning) = match path.as_deref().map(ProfileStore::load) {
            Some(Ok(preferences)) => (preferences, None),
            Some(Err(error)) => (Preferences::default(), Some(error)),
            None => (Preferences::default(), None),
        };
        let mut base = preferences.clone();
        if !owns_existing_session {
            // The independent window does not remove tabs that it never restored.
            base.session.clear();
            base.session_active_view = None;
        }
        let mut session = Self {
            path,
            base,
            writer: None,
            repaint,
        };
        if let Err(error) = session.ensure_writer() {
            warning = Some(error);
        }
        (session, preferences, warning)
    }
    fn ensure_writer(&mut self) -> Result<(), String> {
        if self.writer.is_none()
            && let Some(path) = &self.path
        {
            let repaint = Arc::clone(&self.repaint);
            self.writer = Some(PreferenceWriter::start(
                path.clone(),
                self.base.clone(),
                move || repaint(),
            )?);
        }
        Ok(())
    }
    pub fn request(&mut self, snapshot: Preferences) -> Result<(), String> {
        self.ensure_writer()?;
        if let Some(writer) = &self.writer {
            writer.request(snapshot)?;
        }
        Ok(())
    }
    pub fn poll(&self) -> Option<Result<(), String>> {
        self.writer.as_ref().and_then(PreferenceWriter::poll)
    }
    pub fn finish(&mut self) -> Result<(), String> {
        match self.writer.as_mut() {
            Some(writer) => writer.finish(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{PageColors, Zoom};
    use crate::layout::LayoutMode;

    #[test]
    fn merging_two_windows_keeps_duplicate_views_and_counts_both_opens() {
        let saved = |id: &str, page| StoredDocument {
            view_id: Some(id.into()),
            path: "book.pdf".into(),
            page,
            zoom: Zoom::FitWidth,
            layout: LayoutMode::Single,
            continuous: true,
            rotation: 0,
            colors: PageColors::Original,
            manga: false,
            position: None,
        };
        let mut base = Preferences::default();
        base.remember(saved("history", 3));
        for _ in 0..8 {
            base.record_open(std::path::Path::new("book.pdf"));
        }
        let mut first = base.clone();
        let mut second = base.clone();
        first.session = vec![saved("view-a", 4), saved("view-b", 1)];
        second.session = vec![saved("view-c", 8)];
        for window in [&mut first, &mut second] {
            window.record_open(std::path::Path::new("book.pdf"));
        }
        let disk = first.merge_over(&base, base.clone());
        let disk = second.merge_over(&base, disk);
        assert_eq!(disk.library[0].opens, 10);
        assert_eq!(
            disk.session
                .iter()
                .map(|view| view.page)
                .collect::<Vec<_>>(),
            [8, 4, 1]
        );
        first.session.swap(0, 1);
        let previous = Preferences {
            session: vec![saved("view-a", 4), saved("view-b", 1)],
            ..first.clone()
        };
        let reordered = first.merge_over(&previous, disk);
        assert_eq!(
            reordered
                .session
                .iter()
                .map(|view| view.page)
                .collect::<Vec<_>>(),
            [1, 4, 8]
        );
    }

    #[test]
    fn favorites_are_sorted_and_removed_only_within_the_same_book() {
        let mut p = Preferences::default();
        for (path, page) in [("a/book.pdf", 7), ("b/book.pdf", 3), ("a/book.pdf", 2)] {
            p.favorites.push(Favorite {
                path: path.into(),
                page,
                label: format!("Page {page}"),
            });
        }
        let a = Path::new("a/book.pdf");
        assert_eq!(
            p.favorites_for(a)
                .iter()
                .map(|f| f.page)
                .collect::<Vec<_>>(),
            vec![2, 7]
        );
        assert!(p.remove_favorite(a, 2));
        assert!(!p.remove_favorite(a, 3));
        assert_eq!(p.favorites_for(Path::new("b/book.pdf"))[0].page, 3);
        assert_eq!(p.favorites_for(a)[0].page, 7);
        assert!(p.favorites_for(Path::new("missing.pdf")).is_empty());
    }

    #[test]
    fn preferences_roundtrip_and_defaults() {
        let p = Preferences {
            reading_totals: Default::default(),
            print_profiles: Vec::new(),
            markup_color: [255, 230, 50],
            theme: Theme::Dark,
            sidebar_open: true,
            restore_session: true,
            native_titlebar: false,
            reduce_motion: false,
            recent: vec![StoredDocument {
                view_id: None,
                path: PathBuf::from("Lecturas/niño.pdf"),
                page: 42,
                zoom: Zoom::Percent(200),
                layout: LayoutMode::Book,
                continuous: true,
                rotation: 3,
                colors: PageColors::Grayscale,
                manga: true,
                position: None,
            }],
            session_active_view: Some("vista-otro".into()),
            session: vec![StoredDocument {
                view_id: Some("vista-otro".into()),
                path: PathBuf::from("otro.pdf"),
                page: 0,
                zoom: Zoom::FitPage,
                layout: LayoutMode::Facing,
                continuous: false,
                rotation: 0,
                colors: PageColors::Original,
                manga: false,
                position: None,
            }],
            favorites: vec![Favorite {
                path: PathBuf::from("otro.pdf"),
                page: 0,
                label: "Introducción".into(),
            }],
            library: Vec::new(),
            collections: Vec::new(),
        };
        let text = toml::to_string(&p).unwrap();
        assert_eq!(toml::from_str::<Preferences>(&text).unwrap(), p);
        assert_eq!(
            toml::from_str::<Preferences>("").unwrap(),
            Preferences::default()
        );
        assert!(toml::from_str::<Preferences>("theme = 'unknown'").is_err());
    }
    #[test]
    fn library_counts_opens_and_removes_history_without_touching_files() {
        let mut preferences = Preferences::default();
        let saved = StoredDocument {
            view_id: None,
            path: PathBuf::from("book.pdf"),
            page: 2,
            zoom: Zoom::FitWidth,
            layout: LayoutMode::Single,
            continuous: true,
            rotation: 0,
            colors: PageColors::Original,
            manga: false,
            position: None,
        };
        preferences.remember(saved.clone());
        preferences.record_open(&saved.path);
        preferences.record_open(&saved.path);
        assert_eq!(preferences.library[0].opens, 2);
        let encoded = toml::to_string(&preferences).unwrap();
        assert_eq!(
            ProfileStore::load(Path::new("does-not-exist.toml")).unwrap(),
            Preferences::default()
        );
        assert_eq!(
            toml::from_str::<Preferences>(&encoded).unwrap(),
            preferences
        );
        preferences.forget(&saved.path);
        assert!(preferences.library.is_empty() && preferences.recent.is_empty());
    }

    #[test]
    fn an_unchanged_window_preserves_the_profile_verbatim() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts")
            .join(format!("profile-unchanged-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("preferences.toml");
        let user_file = "# conservar este comentario\ntheme = \"dark\"\n";
        fs::write(&path, user_file).unwrap();

        // The disk profile may belong to a different window than this snapshot.
        let snapshot = Preferences::default();
        let merged = ProfileStore::save_merged(&snapshot, &path, &snapshot).unwrap();
        assert_eq!(merged.theme, Theme::Dark);
        assert_eq!(fs::read_to_string(path).unwrap(), user_file);
    }

    #[test]
    fn oversized_profiles_are_rejected_without_replacement() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts")
            .join(format!("profile-oversized-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("preferences.toml");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_PROFILE_BYTES + 1).unwrap();
        drop(file);
        let snapshot = Preferences::default();
        assert_eq!(ProfileStore::load(&path).unwrap_err(), PROFILE_SIZE_ERROR);
        assert_eq!(
            ProfileStore::save_merged(&snapshot, &path, &snapshot).unwrap_err(),
            PROFILE_SIZE_ERROR
        );
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_PROFILE_BYTES + 1);
    }

    #[test]
    fn overlapping_windows_preserve_each_others_favorites_and_sessions() {
        let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts")
            .join(format!(
                "preferences-merge-{}-{}.toml",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let mut first = Preferences::default();
        let mut second = Preferences::default();
        first.favorites.push(Favorite {
            path: PathBuf::from("shared.pdf"),
            page: 1,
            label: "A".into(),
        });
        second.favorites.push(Favorite {
            path: PathBuf::from("shared.pdf"),
            page: 2,
            label: "B".into(),
        });
        let saved = |name: &str| StoredDocument {
            view_id: None,
            path: PathBuf::from(name),
            page: 2,
            zoom: Zoom::FitWidth,
            layout: LayoutMode::Single,
            continuous: true,
            rotation: 0,
            colors: PageColors::Original,
            manga: false,
            position: None,
        };
        first.session.push(saved("first.pdf"));
        second.session.push(saved("second.pdf"));
        let default = Preferences::default();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                ProfileStore::save_merged(&first, &path, &default).unwrap();
            });
            scope.spawn(|| {
                ProfileStore::save_merged(&second, &path, &default).unwrap();
            });
        });
        let merged = ProfileStore::load(&path).unwrap();
        assert_eq!(merged.favorites.len(), 2);
        assert_eq!(merged.session.len(), 2);
        let first_base = first.clone();
        first.theme = Theme::Dark;
        ProfileStore::save_merged(&first, &path, &first_base).unwrap();
        let after = ProfileStore::load(&path).unwrap();
        assert_eq!(after.favorites.len(), 2);
        assert_eq!(after.session.len(), 2);
        assert_eq!(after.theme, Theme::Dark);
    }
}
