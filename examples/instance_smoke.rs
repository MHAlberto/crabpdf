//! Real processes use isolated profiles and the installed reader entry point.
use crabpdf::config::ProfileStore;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

struct Reader(Child);

impl Reader {
    fn start(
        executable: &Path,
        root: &Path,
        profile: &str,
        files: &[&str],
        separate: bool,
    ) -> io::Result<Self> {
        let mut command = Command::new(executable);
        command
            .current_dir(root)
            .env("HOME", root)
            .env("LOCALAPPDATA", root)
            .env("CRABPDF_DATA_DIR", root.join(format!("{profile}-data")))
            .arg("--config")
            .arg(root.join(format!("{profile}.toml")));
        if separate {
            command.arg("--new-window");
        }
        command.arg("--").args(files).spawn().map(Self)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until(mut condition: impl FnMut() -> io::Result<bool>, message: &str) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        if condition()? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, message))
}

fn tabs(root: &Path, profile: &str, names: &[&str]) -> bool {
    ProfileStore::load(&root.join(format!("{profile}.toml"))).is_ok_and(|preferences| {
        preferences
            .session
            .iter()
            .map(|tab| tab.path.file_name())
            .eq(names.iter().map(|name| Some(std::ffi::OsStr::new(name))))
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(executable), Some(root), Some(fixture), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return Err("Usage: instance_smoke EXECUTABLE FRESH_OUTPUT PDF".into());
    };
    let executable = std::path::absolute(executable)?;
    let root = std::path::absolute(root)?;
    if root.exists() {
        return Err("Use a fresh output directory".into());
    }
    let [first, second, third] = [
        "Primer libro π.pdf",
        "-Segundo libro ñ.pdf",
        "Tercero Ω.pdf",
    ];
    fs::create_dir_all(&root)?;
    for name in [first, second, third] {
        fs::copy(&fixture, root.join(name))?;
    }

    let mut primary = Reader::start(&executable, &root, "main", &[first], false)?;
    until(|| Ok(tabs(&root, "main", &[first])), "primary did not open")?;
    let mut relay = Reader::start(&executable, &root, "main", &[second, third], false)?;
    until(
        || match relay.0.try_wait()? {
            None => Ok(false),
            Some(status) if status.success() => Ok(true),
            Some(status) => Err(io::Error::other(format!("relay exited with {status}"))),
        },
        "secondary did not exit after acknowledging both paths",
    )?;
    until(
        || Ok(tabs(&root, "main", &[first, second, third])),
        "primary did not persist all three tabs",
    )?;

    let mut other = Reader::start(&executable, &root, "other", &[third], false)?;
    until(
        || Ok(tabs(&root, "other", &[third])),
        "other profile did not open",
    )?;
    assert!(primary.0.try_wait()?.is_none());
    assert!(other.0.try_wait()?.is_none());
    assert!(tabs(&root, "main", &[first, second, third]));

    // Each process owns its own view even when both show the same document.
    let profile = root.join("main.toml");
    let original = ProfileStore::load(&profile)?.session;
    let mut separate = Reader::start(&executable, &root, "main", &[second], true)?;
    until(
        || {
            Ok(ProfileStore::load(&profile).is_ok_and(|preferences| {
                let views = &preferences.session;
                views.len() == original.len() + 1
                    && original.iter().all(|prior| {
                        views
                            .iter()
                            .any(|view| view.view_id == prior.view_id && view.path == prior.path)
                    })
                    && views.iter().any(|view| {
                        view.path.file_name() == Some(std::ffi::OsStr::new(second))
                            && view.view_id.is_some()
                            && original.iter().all(|prior| prior.view_id != view.view_id)
                    })
            }))
        },
        "the independent window did not save its view alongside the primary tabs",
    )?;
    assert!(separate.0.try_wait()?.is_none());
    assert!(primary.0.try_wait()?.is_none());
    drop(separate);

    // Process termination skips Rust destructors and leaves a stale endpoint.
    drop(primary);
    let mut recovered = Reader::start(&executable, &root, "main", &[third], false)?;
    until(
        || Ok(tabs(&root, "main", &[third])),
        "stale endpoint prevented recovery",
    )?;
    assert!(recovered.0.try_wait()?.is_none());
    let mut second_relay = Reader::start(&executable, &root, "main", &[first], false)?;
    until(
        || {
            Ok(second_relay
                .0
                .try_wait()?
                .is_some_and(|status| status.success()))
        },
        "recovered primary did not acknowledge the next launch",
    )?;
    until(
        || Ok(tabs(&root, "main", &[third, first])),
        "recovered primary did not open the forwarded path",
    )?;
    println!(
        "Document forwarding, profile isolation, independent windows and crash recovery passed."
    );
    Ok(())
}
