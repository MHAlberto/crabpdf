use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SERIAL: AtomicU64 = AtomicU64::new(0);
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Write beside the destination, flush, then replace it in one filesystem rename.
/// A failed writer leaves the previous file intact. No whole-document buffer.
pub fn atomic_write(
    path: &Path,
    writer: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    atomic_write_with(path, writer, false, |temporary, output| {
        fs::rename(temporary, output)
    })
}

/// Publish a complete new file, failing if the destination already exists.
/// Uses a hard link when supported, and falls back to an exclusive `create_new` copy
/// on filesystems without hard links (such as FAT32 or exFAT).
pub(crate) fn atomic_write_new(
    path: &Path,
    writer: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    atomic_write_with(
        path,
        writer,
        true,
        |temporary, output| match fs::hard_link(temporary, output) {
            Ok(()) => Ok(()),
            Err(error) if is_hard_link_unsupported(&error) => {
                publish_new_without_hard_link(temporary, output)
            }
            Err(error) => Err(error),
        },
    )
}

fn is_hard_link_unsupported(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    #[cfg(windows)]
    {
        // ERROR_INVALID_FUNCTION (1) and ERROR_NOT_SUPPORTED (50) on FAT32/exFAT/network shares.
        matches!(error.raw_os_error(), Some(1 | 50))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn publish_new_without_hard_link(temporary: &Path, output: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut destination = options.open(output)?;
    let mut source = File::open(temporary)?;
    if let Err(error) = io::copy(&mut source, &mut destination).and_then(|_| destination.sync_all())
    {
        drop(destination);
        let _ = fs::remove_file(output);
        return Err(error);
    }
    Ok(())
}

fn atomic_write_with(
    path: &Path,
    writer: impl FnOnce(&mut File) -> io::Result<()>,
    private: bool,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Falta el nombre de archivo.")
    })?;
    let mut temporary = None;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    if private {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
    }
    for _ in 0..100 {
        let mut candidate = name.to_os_string();
        candidate.push(format!(
            ".tmp-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let candidate = parent.join(candidate);
        match options.open(&candidate) {
            Ok(file) => {
                temporary = Some((Temporary(candidate), file));
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    let (temporary, mut file) =
        temporary.ok_or_else(|| io::Error::other("No se pudo crear un archivo temporal único."))?;
    writer(&mut file)?;
    file.sync_all()?;
    drop(file);
    publish(&temporary.0, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn new_copy_does_not_replace_an_existing_file() {
        let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts")
            .join(format!("atomic-new-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("copy.pdf");
        fs::write(&path, "original").unwrap();
        assert!(atomic_write_new(&path, |file| file.write_all(b"copy")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        fs::remove_file(&path).unwrap();
        atomic_write_new(&path, |file| file.write_all(b"copy")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"copy");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn failed_write_preserves_existing_file() {
        let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts/atomic-write-test");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("preferences.toml");
        fs::write(&path, "old").unwrap();
        assert!(
            atomic_write(&path, |file| {
                file.write_all(b"partial")?;
                Err(io::Error::other("Simulated failure"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"old");
        atomic_write(&path, |file| file.write_all(b"new")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn fallback_publish_without_hard_link_never_overwrites_existing_file() {
        let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("artifacts")
            .join(format!("atomic-fallback-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let source = folder.join("source.tmp");
        let output = folder.join("copy.pdf");
        fs::write(&source, b"fresh-content").unwrap();
        fs::write(&output, b"existing-content").unwrap();

        let err = publish_new_without_hard_link(&source, &output).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&output).unwrap(), b"existing-content");

        fs::remove_file(&output).unwrap();
        publish_new_without_hard_link(&source, &output).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"fresh-content");
        let _ = fs::remove_dir_all(&folder);
    }
}
