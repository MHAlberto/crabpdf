use super::{Registration, Status};
use crate::{fileops::atomic_write, formats};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(in crate::desktop) const DEBIAN_EXE: &str = "/opt/crabpdf/crabpdf";
const DEBIAN_ENTRY: &str = "crabpdf.desktop";
const DEBIAN_EXEC: &str = "Exec=/usr/bin/crabpdf -- %F";
const PORTABLE_ENTRY: &str = "crabpdf-portable.desktop";
const PORTABLE_MARKER: &str = "X-CrabPDF-Portable=true";
const TEMPLATE: &str = include_str!("../../../installer/linux/crabpdf.desktop");
const LOGO: &str = include_str!("../../../assets/crabpdf-logo.svg");
const ICON_MARKER: &str = "<!-- CrabPDF portable integration -->\n";
const MAX_RESOURCE: usize = 64 * 1024;

struct Portable {
    apps: PathBuf,
    icon: PathBuf,
}

impl Portable {
    fn from_xdg(data: &Path) -> Self {
        Self {
            apps: data.join("applications"),
            icon: data.join("icons/hicolor/scalable/apps/crabpdf-portable.svg"),
        }
    }

    fn entry(&self) -> PathBuf {
        self.apps.join(PORTABLE_ENTRY)
    }

    fn registration(&self, exe: &Path) -> io::Result<Registration> {
        let Some(contents) = read_resource(&self.entry())? else {
            return Ok(Registration::Absent);
        };
        // Even another CrabPDF portable launcher's executable must belong to the current
        // copy to be changed. The reserved filename alone is insufficient.
        if contents.lines().any(|line| line == PORTABLE_MARKER)
            && let Ok(expected) = desktop_exec(exe)
            && contents.lines().any(|line| line == expected)
        {
            return Ok(Registration::Current);
        }
        Ok(Registration::Other)
    }

    fn change(&self, register: bool, exe: &Path, mime_types: &str) -> io::Result<()> {
        if register {
            fs::create_dir_all(&self.apps)?;
        }
        let folder = match File::open(&self.apps) {
            Ok(folder) => folder,
            Err(error) if !register && error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        folder.try_lock().map_err(io::Error::from)?;
        let registration = self.registration(exe)?;
        if matches!(registration, Registration::Other) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "La entrada portable de XDG pertenece a otra copia o aplicación.",
            ));
        }

        let icon = read_resource(&self.icon)?;
        let owns_icon = icon
            .as_ref()
            .is_some_and(|value| value.starts_with(ICON_MARKER));
        if register {
            if icon.is_some() && !owns_icon {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "El icono portable de XDG ya pertenece a otra aplicación.",
                ));
            }
            let contents = portable_entry(exe, mime_types)?;
            let parent = self.icon.parent().expect("fixed hicolor path has a parent");
            fs::create_dir_all(parent)?;
            atomic_write(&self.icon, |file| {
                file.write_all(ICON_MARKER.as_bytes())?;
                file.write_all(LOGO.as_bytes())
            })?;
            if let Err(error) =
                atomic_write(&self.entry(), |file| file.write_all(contents.as_bytes()))
            {
                if !owns_icon {
                    let _ = fs::remove_file(&self.icon);
                }
                return Err(error);
            }
        } else {
            if matches!(registration, Registration::Current) {
                fs::remove_file(self.entry())?;
            }
            if owns_icon {
                fs::remove_file(&self.icon)?;
            }
        }

        if let Some(program) = command_path(Path::new("update-desktop-database")) {
            let status = Command::new(program)
                .arg(&self.apps)
                .stdin(Stdio::null())
                .status()?;
            if !status.success() {
                return Err(io::Error::other(
                    "El cambio se guardó, pero no se actualizó la base de aplicaciones XDG.",
                ));
            }
        }
        Ok(())
    }
}

fn read_resource(path: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_file() || metadata.len() > MAX_RESOURCE as u64 => {
            Err(io::Error::other(
                "El recurso existente de XDG no corresponde al registro de CrabPDF.",
            ))
        }
        Ok(_) => {
            let mut contents = String::new();
            File::open(path)?
                .take((MAX_RESOURCE + 1) as u64)
                .read_to_string(&mut contents)?;
            if contents.len() > MAX_RESOURCE {
                return Err(io::Error::other(
                    "El recurso de XDG excede el tamaño esperado.",
                ));
            }
            Ok(Some(contents))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn xdg_data_home() -> io::Result<PathBuf> {
    absolute_env("XDG_DATA_HOME")
        .or_else(|| absolute_env("HOME").map(|home| home.join(".local/share")))
        .ok_or_else(|| io::Error::other("XDG no informó un directorio de datos del usuario."))
}

fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn registered_debian(user_data: &Path) -> io::Result<bool> {
    let dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for dir in std::iter::once(user_data.to_owned())
        .chain(env::split_paths(&dirs))
        .filter(|dir| dir.is_absolute())
    {
        let path = dir.join("applications").join(DEBIAN_ENTRY);
        if let Some(contents) = read_resource(&path)? {
            return Ok(contents.lines().any(|line| line == DEBIAN_EXEC)
                && contents
                    .lines()
                    .any(|line| line.starts_with("MimeType=application/pdf;"))
                && executable(Path::new("/usr/bin/crabpdf")));
        }
    }
    Ok(false)
}

fn desktop_exec(exe: &Path) -> io::Result<String> {
    let exe = exe.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "La ruta del ejecutable debe ser UTF-8 para XDG.",
        )
    })?;
    if exe.contains('=') || exe.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "XDG no admite «=» ni caracteres de control en la ruta del ejecutable.",
        ));
    }
    // Exec has two escaping layers: the value's escaping, then command-argument quoting.
    // GIO checks argv[0] before expanding %%. When the executable name includes
    // a percent literal, env becomes argv[0] and execs CrabPDF without a shell.
    let mut value = String::from(if exe.contains('%') {
        "Exec=/usr/bin/env -- \""
    } else {
        "Exec=\""
    });
    for ch in exe.chars() {
        match ch {
            '\\' => value.push_str(r"\\\\"),
            '"' | '$' | '\x60' => {
                value.push_str(r"\\");
                value.push(ch);
            }
            '%' => value.push_str("%%"),
            _ => value.push(ch),
        }
    }
    value.push_str("\" -- %F");
    Ok(value)
}

fn portable_entry(exe: &Path, mime_types: &str) -> io::Result<String> {
    let mut entry = String::new();
    let exec = desktop_exec(exe)?;
    let try_exec = format!(
        "TryExec={}",
        exe.to_str()
            .expect("desktop_exec checked UTF-8")
            .replace('\\', r"\\")
    );
    for line in TEMPLATE.lines() {
        let line = if line.starts_with("Exec=") {
            &exec
        } else if line.starts_with("TryExec=") {
            &try_exec
        } else if line.starts_with("Name=") {
            "Name=CrabPDF (portable)"
        } else if line.starts_with("Icon=") {
            "Icon=crabpdf-portable"
        } else if line.starts_with("MimeType=") {
            entry.push_str("MimeType=");
            mime_types
        } else {
            line
        };
        entry.push_str(line);
        entry.push('\n');
    }
    entry.push_str(PORTABLE_MARKER);
    entry.push('\n');
    Ok(entry)
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn command_path(program: &Path) -> Option<PathBuf> {
    if program.is_absolute() {
        return executable(program).then(|| program.to_owned());
    }
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(program))
        .find(|path| executable(path))
}

fn supports_rar(tool: &Path) -> bool {
    let Ok(output) = Command::new(tool).arg("i").stdin(Stdio::null()).output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    has_rar_decoders(&String::from_utf8_lossy(&output.stdout))
}

fn has_rar_decoders(inventory: &str) -> bool {
    // A DFSG build can recognize both container headers without carrying the
    // non-free decompressors. Only the decoder inventory establishes support.
    let Some((_, codecs)) = inventory.split_once("Codecs:") else {
        return false;
    };
    let mut available = [false; 4];
    for line in codecs
        .lines()
        .take_while(|line| !line.starts_with("Hashers:"))
    {
        let decoder = match line.split_ascii_whitespace().last() {
            Some("Rar1") => 0,
            Some("Rar2") => 1,
            Some("Rar3") => 2,
            Some("Rar5") => 3,
            _ => continue,
        };
        available[decoder] = true;
    }
    available.into_iter().all(|supported| supported)
}

fn supported_mimes() -> String {
    let has_tool = |name| command_path(&formats::tool(name)).is_some();
    let can_convert = has_tool("mutool");
    let archive = command_path(&formats::tool("7z"));
    let mime_types = TEMPLATE
        .lines()
        .find_map(|line| line.strip_prefix("MimeType="))
        .unwrap_or("");
    let mut available = String::new();
    for mime_type in mime_types.split_terminator(';') {
        let supported = match mime_type {
            "application/pdf" => true,
            "application/epub+zip" => can_convert,
            "image/vnd.djvu" => has_tool("ddjvu") && has_tool("djvutoxml"),
            "application/x-cbz" => can_convert && archive.is_some(),
            "application/x-cbr" => can_convert && archive.as_deref().is_some_and(supports_rar),
            _ => false,
        };
        if supported {
            available.push_str(mime_type);
            available.push(';');
        }
    }
    available
}

pub fn change(register: bool) -> io::Result<()> {
    let exe = env::current_exe()?.canonicalize()?;
    if exe == Path::new(DEBIAN_EXE) {
        return Err(io::Error::other(
            "El gestor de paquetes administra las asociaciones del paquete DEB.",
        ));
    }
    // Run decoder discovery and the RAR capability probe only for an explicit registration.
    let mime_types = if register {
        supported_mimes()
    } else {
        String::new()
    };
    Portable::from_xdg(&xdg_data_home()?).change(register, &exe, &mime_types)
}

pub(super) fn status() -> io::Result<Status> {
    let exe = env::current_exe()?.canonicalize()?;
    let debian = exe == Path::new(DEBIAN_EXE);
    let data_home = xdg_data_home()?;
    let registration = if debian {
        if registered_debian(&data_home)? {
            Registration::Current
        } else {
            Registration::Absent
        }
    } else {
        Portable::from_xdg(&data_home).registration(&exe)?
    };
    let expected_default = if debian { DEBIAN_ENTRY } else { PORTABLE_ENTRY };
    let default_pdf = command_path(Path::new("xdg-mime"))
        .and_then(|program| {
            Command::new(program)
                .args(["query", "default", "application/pdf"])
                .stdin(Stdio::null())
                .output()
                .ok()
        })
        .filter(|answer| answer.status.success())
        .and_then(|answer| String::from_utf8(answer.stdout).ok())
        .and_then(|answer| {
            let handler = answer.trim();
            if handler.is_empty() {
                None
            } else {
                Some(handler == expected_default && matches!(registration, Registration::Current))
            }
        });
    let note = match (debian, registration) {
        (true, _) => "El gestor de paquetes administra este registro.",
        (false, Registration::Other) => "El registro portable existente pertenece a otra copia.",
        _ => "Este registro XDG se aplica a tu cuenta de usuario.",
    };
    Ok(Status {
        registration,
        default_pdf,
        can_register: !debian
            && matches!(registration, Registration::Absent)
            && desktop_exec(&exe).is_ok(),
        can_remove: !debian && matches!(registration, Registration::Current),
        can_open_settings: settings_command().is_some(),
        note,
    })
}

fn settings_command() -> Option<Command> {
    let desktop = env::var("XDG_CURRENT_DESKTOP").ok()?;
    for name in desktop.split(':') {
        if name.eq_ignore_ascii_case("xfce") {
            return command_path(Path::new("xfce4-mime-settings")).map(Command::new);
        }
        if name.eq_ignore_ascii_case("kde") {
            let mut command = Command::new(command_path(Path::new("keditfiletype"))?);
            command.arg("application/pdf");
            return Some(command);
        }
    }
    None
}

pub(super) fn open_settings() -> io::Result<()> {
    let mut command = settings_command().ok_or_else(|| {
        io::Error::other("Este escritorio selecciona el lector desde el gestor de archivos.")
    })?;
    // The caller runs on a background thread. Reap the process and refresh
    // the default-reader status once the settings dialog closes.
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "No se pudo abrir la configuración del escritorio. {status}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_both_exec_layers_and_keeps_file_tokens_outside_quotes() {
        let exe = Path::new("/tmp/Edición 100% &$\x60\"\\ lector/crabpdf");
        assert_eq!(
            desktop_exec(exe).unwrap(),
            r#"Exec=/usr/bin/env -- "/tmp/Edición 100%% &\\$\\`\\"\\\\ lector/crabpdf" -- %F"#
        );
        assert!(desktop_exec(Path::new("/tmp/edición=v2/crabpdf")).is_err());
        assert!(desktop_exec(Path::new("/tmp/edición\nExec=otro/crabpdf")).is_err());
    }

    #[test]
    fn listing_rar_formats_without_decoders_does_not_enable_cbr() {
        let formats = "Formats:\n 0 F Rar rar\n 0 F Rar5 rar\nCodecs:\n";
        assert!(!has_rar_decoders(formats));
        let decoders = " 0 D 40301 Rar1\n 0 D 40302 Rar2\n 0 D 40303 Rar3\n 0 D 40305 Rar5\n";
        assert!(has_rar_decoders(&format!("{formats}{decoders}Hashers:\n")));
        assert!(!has_rar_decoders(&format!("{formats}Hashers:\n{decoders}")));
    }

    #[test]
    fn ownership_requires_a_marker_and_exact_executable() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("artifacts/system-integration-test");
        let portable = Portable::from_xdg(&folder);
        fs::create_dir_all(&portable.apps).unwrap();
        let exe = Path::new("/tmp/Edición 0.8.2/crabpdf");
        let expected = portable_entry(exe, "application/pdf;").unwrap();
        fs::write(portable.entry(), expected).unwrap();
        assert!(matches!(
            portable.registration(exe).unwrap(),
            Registration::Current
        ));
        assert!(matches!(
            portable
                .registration(Path::new("/tmp/Otra copia/crabpdf"))
                .unwrap(),
            Registration::Other
        ));
        fs::write(portable.entry(), desktop_exec(exe).unwrap()).unwrap();
        assert!(portable.change(false, exe, "").is_err());
        assert!(portable.entry().is_file());
        fs::remove_file(portable.entry()).unwrap();
    }
}
