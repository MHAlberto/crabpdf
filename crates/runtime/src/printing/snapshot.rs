//! Consistent print snapshots and orphan temporary directory janitor.
use crate::source::fingerprint;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const SNAPSHOT_DIR_NAME: &str = "print-snapshots";

/// Immutable PDF source handed to the isolated print worker so later edits in the reader
/// can never mutate an in-flight print job silently.
#[derive(Debug)]
pub enum PrintSnapshot {
    /// Original unmodified PDF on disk (zero duplication) guarded by its fingerprint.
    DirectSource {
        path: PathBuf,
        expected_fingerprint: Option<u64>,
    },
    /// Temporary consistent snapshot containing unsaved marks or converted non-PDF content.
    TemporaryCopy {
        path: PathBuf,
        directory: PathBuf,
        keep_on_drop: bool,
    },
}

impl PrintSnapshot {
    pub fn direct(path: PathBuf) -> Self {
        let expected_fingerprint = fingerprint(&path);
        Self::DirectSource {
            path,
            expected_fingerprint,
        }
    }

    pub fn create_temporary(data_root: &Path, unique_hex: &str) -> io::Result<Self> {
        let base = data_root.join(SNAPSHOT_DIR_NAME);
        fs::create_dir_all(&base)?;
        let directory = base.join(unique_hex);
        fs::create_dir(&directory)?;
        let path = directory.join("snapshot.pdf");
        Ok(Self::TemporaryCopy {
            path,
            directory,
            keep_on_drop: false,
        })
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::DirectSource { path, .. } | Self::TemporaryCopy { path, .. } => path,
        }
    }

    pub fn verify_unchanged(&self) -> io::Result<()> {
        match self {
            Self::DirectSource {
                path,
                expected_fingerprint,
            } => {
                if expected_fingerprint.is_some() && fingerprint(path) != *expected_fingerprint {
                    return Err(io::Error::other(
                        "El PDF de origen cambió en disco durante el trabajo de impresión.",
                    ));
                }
                Ok(())
            }
            Self::TemporaryCopy { path, .. } => {
                if !path.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        "La instantánea temporal de impresión dejó de existir.",
                    ));
                }
                Ok(())
            }
        }
    }

    pub fn into_kept_path(mut self) -> PathBuf {
        if let Self::TemporaryCopy { keep_on_drop, .. } = &mut self {
            *keep_on_drop = true;
        }
        self.path().to_path_buf()
    }
}

impl Drop for PrintSnapshot {
    fn drop(&mut self) {
        if let Self::TemporaryCopy {
            path,
            directory,
            keep_on_drop,
        } = self
            && !*keep_on_drop
        {
            let _ = fs::remove_file(path);
            let _ = fs::remove_dir_all(directory);
        }
    }
}

/// Removes abandoned print snapshot and legacy print temp folders older than `max_age`.
pub fn cleanup_stale_print_dirs(data_root: &Path, max_age: Duration) -> usize {
    let mut removed = 0;
    let now = SystemTime::now();
    for subdir in [SNAPSHOT_DIR_NAME, "print"] {
        let dir = data_root.join(subdir);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified = meta.modified().unwrap_or(now);
            let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
            if age >= max_age {
                let ok = if meta.is_dir() {
                    fs::remove_dir_all(&path).is_ok()
                } else {
                    fs::remove_file(&path).is_ok()
                };
                if ok {
                    removed += 1;
                }
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_snapshot_cleans_up_on_drop_and_direct_detects_modifications() {
        let root = std::env::temp_dir().join(format!("crabpdf-snap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let snap = PrintSnapshot::create_temporary(&root, "job01").unwrap();
        let snap_path = snap.path().to_path_buf();
        fs::write(&snap_path, b"%PDF-1.4\n").unwrap();
        assert!(snap.verify_unchanged().is_ok());
        drop(snap);
        assert!(!snap_path.exists());

        let direct_file = root.join("book.pdf");
        fs::write(&direct_file, b"original").unwrap();
        let direct = PrintSnapshot::direct(direct_file.clone());
        assert!(direct.verify_unchanged().is_ok());
        fs::write(&direct_file, b"modified contents!").unwrap();
        assert!(direct.verify_unchanged().is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
