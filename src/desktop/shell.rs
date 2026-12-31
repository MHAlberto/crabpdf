use crabpdf_runtime::paths::config_path;
use std::env;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver};

const TAB_MOVE_RECEIPT: &str = "CRABPDF_TAB_MOVE_RECEIPT";

pub fn new_window(path: Option<&Path>) -> Result<(), crabpdf_core::document::ReaderError> {
    new_window_with_paths(
        path,
        &crabpdf_runtime::paths::AppPaths::from_environment(config_path()),
    )
}

pub fn new_window_with_paths(
    path: Option<&Path>,
    paths: &crabpdf_runtime::paths::AppPaths,
) -> Result<(), crabpdf_core::document::ReaderError> {
    let executable = env::current_exe().map_err(platform_error)?;
    let mut command = std::process::Command::new(executable);
    command.arg("--new-window").env_remove(TAB_MOVE_RECEIPT);
    if let Some(config) = &paths.config {
        command.arg("--config").arg(config);
    }
    command.env("CRABPDF_DATA_DIR", &paths.data);
    if let Some(path) = path {
        command.arg("--").arg(path);
    }
    command.spawn().map_err(platform_error)?;
    Ok(())
}

/// Launch a separate process with the exact reading view, without rewriting preferences first.
pub fn document_window_with_paths(
    saved: &crabpdf_application::profile::StoredDocument,
    paths: &crabpdf_runtime::paths::AppPaths,
) -> Result<(), crabpdf_core::document::ReaderError> {
    let mut command =
        document_window_command(env::current_exe().map_err(platform_error)?, saved, paths)?;
    command.spawn().map_err(platform_error)?;
    Ok(())
}

pub(crate) fn move_document_window(
    saved: &crabpdf_application::profile::StoredDocument,
    paths: &crabpdf_runtime::paths::AppPaths,
    repaint: impl FnOnce() + Send + 'static,
) -> Result<Receiver<bool>, crabpdf_core::document::ReaderError> {
    let mut command =
        document_window_command(env::current_exe().map_err(platform_error)?, saved, paths)?;
    command.env(TAB_MOVE_RECEIPT, "1").stdout(Stdio::piped());
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("crabpdf-tab-move".into())
        .spawn(move || {
            let mut child = command.spawn();
            let ready = child.as_mut().ok().is_some_and(|process| {
                process.stdout.take().is_some_and(|mut pipe| {
                    let mut response = [0];
                    pipe.read_exact(&mut response).is_ok() && response == [1]
                })
            });
            let _ = sender.send(ready);
            repaint();
            // Reap the subprocess when its window closes, especially on Unix.
            if let Ok(mut child) = child {
                let _ = child.wait();
            }
        })
        .map_err(platform_error)?;
    Ok(receiver)
}

pub(crate) fn expects_tab_move_receipt() -> bool {
    env::var_os(TAB_MOVE_RECEIPT).is_some_and(|value| value == "1")
}

pub(crate) fn send_tab_move_receipt(ready: bool) {
    let mut stdout = io::stdout().lock();
    let _ = stdout
        .write_all(&[u8::from(ready)])
        .and_then(|()| stdout.flush());
}

fn document_window_command(
    executable: PathBuf,
    saved: &crabpdf_application::profile::StoredDocument,
    paths: &crabpdf_runtime::paths::AppPaths,
) -> Result<std::process::Command, crabpdf_core::document::ReaderError> {
    use crate::{
        document::{PageColors, Zoom},
        layout::LayoutMode,
    };
    let mut command = std::process::Command::new(executable);
    command.arg("--new-window").env_remove(TAB_MOVE_RECEIPT);
    if let Some(config) = &paths.config {
        command.arg("--config").arg(config);
    }
    command.env("CRABPDF_DATA_DIR", &paths.data);
    let zoom = match saved.zoom {
        Zoom::Percent(percent) => percent.to_string(),
        Zoom::FitWidth => "fit-width".into(),
        Zoom::FitHeight => "fit-height".into(),
        Zoom::FitPage => "fit-page".into(),
    };
    let mode = match (saved.layout, saved.continuous) {
        (LayoutMode::Single, false) => "single",
        (LayoutMode::Facing, false) => "facing",
        (LayoutMode::Book, false) => "book",
        (LayoutMode::Single, true) => "continuous",
        (LayoutMode::Facing, true) => "continuous-facing",
        (LayoutMode::Book, true) => "continuous-book",
    };
    let colors = match saved.colors {
        PageColors::Original => "original",
        PageColors::Inverted => "inverted",
        PageColors::Grayscale => "grayscale",
    };
    command
        .arg("--page")
        .arg(saved.page.saturating_add(1).to_string())
        .arg("--zoom")
        .arg(zoom)
        .arg("--view")
        .arg(mode)
        .arg("--rotate")
        .arg((u16::from(saved.rotation % 4) * 90).to_string())
        .arg("--colors")
        .arg(colors);
    if saved.manga {
        command.arg("--manga");
    }
    if let Some(position) = saved.position {
        command.arg("--position").arg(
            serde_json::to_string(&position)
                .map_err(|error| platform_error(std::io::Error::other(error)))?,
        );
    }
    // A filename beginning with "-" must remain a filename.
    command.arg("--").arg(&saved.path);
    Ok(command)
}

pub fn reveal(path: &Path) -> Result<(), crabpdf_core::document::ReaderError> {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("explorer.exe");
        c.arg(format!("/select,{}", path.display()));
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(path);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    command.spawn().map_err(platform_error)?;
    Ok(())
}

/// Normalize and validate an external document URI before handing it to the OS.
/// Allows only `https://`, `http://`, `mailto:`, and bare `www.` links (upgraded to `https://`).
pub(crate) fn normalize_external_url(
    raw: &str,
) -> Result<String, crabpdf_core::document::ReaderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 4096
        || trimmed.chars().any(|c| c.is_control() || c == '"')
    {
        return Err(crabpdf_core::document::ReaderError::new(
            crabpdf_core::document::ErrorKind::File,
            "El enlace tiene un formato no válido.",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let normalized = if lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
    {
        trimmed.to_owned()
    } else if lower.starts_with("www.") {
        format!("https://{trimmed}")
    } else {
        return Err(crabpdf_core::document::ReaderError::new(
            crabpdf_core::document::ErrorKind::File,
            "Este enlace utiliza un protocolo que el lector todavía no abre.",
        ));
    };
    Ok(normalized.replace(' ', "%20"))
}

/// Open an external HTTP(S) or mailto link in the user's default system application
/// without invoking a shell interpreter.
pub fn open_external_url(raw: &str) -> Result<(), crabpdf_core::document::ReaderError> {
    let url = normalize_external_url(raw)?;
    let mut command = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut c = std::process::Command::new("rundll32.exe");
            c.arg("url.dll,FileProtocolHandler")
                .arg(&url)
                .creation_flags(CREATE_NO_WINDOW);
            c
        }
        #[cfg(target_os = "macos")]
        {
            let mut c = std::process::Command::new("open");
            c.arg(&url);
            c
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(&url);
            c
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            crabpdf_core::document::ReaderError::new(
                crabpdf_core::document::ErrorKind::File,
                "No se pudo abrir el enlace en el navegador del sistema.",
            )
            .with_details(error.to_string())
        })?;
    Ok(())
}

fn platform_error(error: std::io::Error) -> crabpdf_core::document::ReaderError {
    crabpdf_core::document::ReaderError::new(
        crabpdf_core::document::ErrorKind::File,
        "No se pudo abrir el servicio del sistema.",
    )
    .with_details(error.to_string())
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use crate::{
        application::{profile::StoredDocument, tabs::ReadingTab},
        cli::{self, Invocation},
        document::{DocumentInfo, PageColors, Zoom},
        layout::LayoutMode,
    };
    #[test]
    fn separate_window_round_trips_the_view_and_profile_without_shell_quoting() {
        let paths = crabpdf_runtime::paths::AppPaths::from_environment(Some(
            "profile with spaces/preferences.toml".into(),
        ));
        let position = serde_json::from_value(serde_json::json!({
            "schema":1,"page":5,"page_x":500000,"page_y":750000,"viewport_x":500000,"viewport_y":500000
        })).unwrap();
        for zoom in [
            Zoom::Percent(125),
            Zoom::FitWidth,
            Zoom::FitPage,
            Zoom::FitHeight,
        ] {
            for layout in [LayoutMode::Single, LayoutMode::Facing, LayoutMode::Book] {
                for continuous in [true, false] {
                    let saved = StoredDocument {
                        view_id: None,
                        path: "-libro con espacios y niño.pdf".into(),
                        page: 5,
                        zoom,
                        layout,
                        continuous,
                        rotation: 3,
                        colors: PageColors::Inverted,
                        manga: true,
                        position: Some(position),
                    };
                    let command =
                        document_window_command("crabpdf.exe".into(), &saved, &paths).unwrap();
                    assert_eq!(command.get_program(), "crabpdf.exe");
                    assert!(
                        command
                            .get_envs()
                            .any(|(key, value)| key == "CRABPDF_DATA_DIR"
                                && value == Some(paths.data.as_os_str()))
                    );
                    let Invocation::Run(options) =
                        cli::parse(command.get_args().map(|arg| arg.to_owned())).unwrap()
                    else {
                        panic!()
                    };
                    assert_eq!(options.files, vec![saved.path.clone()]);
                    assert_eq!(options.config, paths.config);
                    let mut tab = ReadingTab::new(8, saved.path.clone(), None);
                    tab.startup = Some(options.view);
                    tab.finish_open(
                        8,
                        Ok(DocumentInfo {
                            source_fingerprint: None,
                            path: saved.path.clone(),
                            page_count: 10,
                        }),
                        true,
                    );
                    assert_eq!(tab.stored(None), Some(saved));
                }
            }
        }
    }
    #[test]
    fn malformed_or_unknown_positions_and_colors_are_rejected() {
        for value in [
            "{}",
            "not-json",
            r#"{"schema":2,"page":0,"page_x":0,"page_y":0,"viewport_x":0,"viewport_y":0}"#,
            r#"{"schema":1,"page":0,"page_x":1000001,"page_y":0,"viewport_x":0,"viewport_y":0}"#,
        ] {
            assert!(cli::parse(["--position", value].map(Into::into)).is_err());
        }
        assert!(cli::parse(["--colors", "purple"].map(Into::into)).is_err());
    }

    #[test]
    fn external_url_validation_allows_web_and_mailto_and_blocks_unsafe_schemes() {
        assert_eq!(
            normalize_external_url("https://example.com/path?a=1&b=2#top").unwrap(),
            "https://example.com/path?a=1&b=2#top"
        );
        assert_eq!(
            normalize_external_url("HTTPS://Example.COM/doc").unwrap(),
            "HTTPS://Example.COM/doc"
        );
        assert_eq!(
            normalize_external_url("http://localhost:8080/test").unwrap(),
            "http://localhost:8080/test"
        );
        assert_eq!(
            normalize_external_url("mailto:user@example.com").unwrap(),
            "mailto:user@example.com"
        );
        assert_eq!(
            normalize_external_url("  www.rust-lang.org/learn  ").unwrap(),
            "https://www.rust-lang.org/learn"
        );
        assert_eq!(
            normalize_external_url("https://example.com/a b").unwrap(),
            "https://example.com/a%20b"
        );
        for blocked in [
            "",
            "   ",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "cmd:/c calc",
            "https://example.com/\"&calc",
            "https://example.com/\ncalc",
        ] {
            assert!(
                normalize_external_url(blocked).is_err(),
                "expected URL to be rejected: {blocked:?}"
            );
        }
    }
}
