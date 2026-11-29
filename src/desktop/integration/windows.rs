use super::{Registration, Status};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use winreg::{RegKey, enums::*};

const USER_CHOICE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoice";
const OPEN_WITH: &str = r"Software\Classes\.pdf\OpenWithProgids";
const REGISTERED_APPS: &str = r"Software\RegisteredApplications";
const READ: u32 = KEY_READ | KEY_WOW64_32KEY;

pub(in crate::desktop) fn running_setup() -> Option<(&'static str, PathBuf)> {
    let arch = architecture()?;
    let location: OsString = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(installation_key(arch), READ)
        .and_then(|key| key.get_value("InstallLocation"))
        .ok()?;
    let running = fs::canonicalize(env::current_exe().ok()?).ok()?;
    let location = PathBuf::from(location);
    let installed = fs::canonicalize(location.join("crabpdf.exe")).ok()?;
    (running == installed).then_some((arch, location))
}

pub(in crate::desktop) fn architecture() -> Option<&'static str> {
    match env::consts::ARCH {
        "x86_64" => Some("x64"),
        "x86" => Some("x86"),
        _ => None,
    }
}

fn installation_key(arch: &str) -> String {
    format!(r"Software\CrabPDF\Installations\{arch}")
}

fn ini_contains(location: &Path, flag: &str) -> Option<()> {
    let mut contents = String::new();
    File::open(location.join("crabpdf-install.ini"))
        .ok()?
        .take(4097)
        .read_to_string(&mut contents)
        .ok()?;
    if contents.len() > 4096 {
        return None;
    }
    contents
        .trim_start_matches('\u{feff}')
        .lines()
        .skip_while(|line| !line.trim().eq_ignore_ascii_case("[CrabPDF]"))
        .skip(1)
        .take_while(|line| !line.trim().starts_with('['))
        .any(|line| line.trim().eq_ignore_ascii_case(flag))
        .then_some(())
}

fn maintenance_exe(location: &Path) -> Option<PathBuf> {
    let executable = location.join("uninstall.exe");
    if !executable.symlink_metadata().ok()?.file_type().is_file() {
        return None;
    }
    ini_contains(location, "AssociationMaintenance=1")?;
    Some(executable)
}

pub(super) fn status() -> io::Result<Status> {
    let setup = running_setup();
    let mut registration = Registration::Absent;
    let mut can_register = false;
    let mut can_remove = false;
    let mut default_pdf = None;
    let mut registration_pending = false;
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    if let Some(arch) = architecture() {
        let prog_id = format!("CrabPDF.{arch}");
        let classes = RegKey::predef(HKEY_CLASSES_ROOT);
        // Read only. UserChoice is owned by Windows. The merged class assignment is the
        // fallback when the per-user choice is absent.
        if let Some(handler) = read_value::<String>(&current_user, USER_CHOICE, "ProgId")?
            .or(read_value(&classes, ".pdf", "")?)
        {
            let command: Option<OsString> =
                read_value(&classes, &format!(r"{handler}\shell\open\command"), "")?;
            if handler.eq_ignore_ascii_case(&prog_id) {
                default_pdf = match (&setup, command) {
                    (Some((_, location)), Some(command)) => {
                        Some(owned_command(&command, &location.join("crabpdf.exe")))
                    }
                    _ => None,
                };
            } else if command.is_some() {
                default_pdf = Some(false);
            }
        }
        let command_key = format!(r"Software\Classes\{prog_id}\shell\open\command");
        let command = read_value::<OsString>(&current_user, &command_key, "")?;
        if let Some((_, location)) = &setup {
            let can_change = maintenance_exe(location).is_some();
            registration_pending =
                can_change && ini_contains(location, "AssociationsPending=1").is_some();
            let owned = command
                .as_deref()
                .is_some_and(|value| owned_command(value, &location.join("crabpdf.exe")));
            let capabilities = format!(r"{}\Capabilities", installation_key(arch));
            let open_with = read_value::<OsString>(&current_user, OPEN_WITH, &prog_id)?.is_some();
            let registered =
                read_value::<String>(&current_user, REGISTERED_APPS, &format!("CrabPDF ({arch})"))?
                    .is_some_and(|value| value.eq_ignore_ascii_case(&capabilities));
            let supports_pdf = read_value::<String>(
                &current_user,
                &format!(r"{capabilities}\FileAssociations"),
                ".pdf",
            )?
            .is_some_and(|value| value.eq_ignore_ascii_case(&prog_id));
            registration = if owned && open_with && registered && supports_pdf {
                Registration::Current
            } else if command.is_some() && !owned {
                Registration::Other
            } else {
                Registration::Absent
            };
            can_register =
                can_change && !matches!(registration, Registration::Current | Registration::Other);
            can_remove = can_change && owned;
        } else if command.is_some() {
            registration = Registration::Other;
        }
    }
    Ok(Status {
        registration,
        default_pdf,
        can_register,
        can_remove,
        can_open_settings: true,
        registration_pending,
        note: if setup.is_none() {
            "El instalador de CrabPDF administra las asociaciones de Windows."
        } else if !can_register && !can_remove {
            "Usa el instalador para administrar el registro de esta instalación."
        } else {
            "Windows permite elegir la aplicación predeterminada desde Configuración."
        },
    })
}

fn read_value<T: winreg::types::FromRegValue>(
    root: &RegKey,
    key: &str,
    value: &str,
) -> io::Result<Option<T>> {
    match root
        .open_subkey_with_flags(key, READ)
        .and_then(|opened| opened.get_value(value))
    {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn owned_command(command: &OsStr, exe: &Path) -> bool {
    let mut current = OsString::from("\"");
    current.push(exe);
    current.push("\"");
    let mut legacy = current.clone();
    current.push(r#" -- "%1""#);
    legacy.push(r#" "%1""#);
    command.eq_ignore_ascii_case(&current) || command.eq_ignore_ascii_case(&legacy)
}

pub(super) fn change(register: bool) -> io::Result<()> {
    maintain(if register {
        "/ASSOCIATIONS=on"
    } else {
        "/ASSOCIATIONS=off"
    })
}

pub(super) fn repair() -> io::Result<()> {
    maintain("/ASSOCIATIONS=repair")
}

fn maintain(action: &str) -> io::Result<()> {
    let (_, location) = running_setup()
        .ok_or_else(|| io::Error::other("Esta copia no tiene una instalación compatible."))?;
    let executable = maintenance_exe(&location).ok_or_else(|| {
        io::Error::other("El instalador no admite mantenimiento de asociaciones.")
    })?;
    // NSIS uses an unquoted, absolute _?= directory as its final raw argument.
    let mut install_dir = OsString::from("_?=");
    install_dir.push(&location);
    let exit = Command::new(executable)
        .args(["/S", action])
        .raw_arg(install_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !exit.success() {
        return Err(io::Error::other(format!(
            "El instalador no completó el cambio. {exit}"
        )));
    }
    Ok(())
}

pub(super) fn open_settings() -> io::Result<()> {
    let windows = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Windows no informó el directorio del sistema."))?;
    Command::new(windows.join("explorer.exe"))
        .arg("ms-settings:defaultapps")
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_installed_executable_commands_are_owned() {
        let exe = Path::new(r"C:\Lecturas niño\crabpdf.exe");
        assert!(owned_command(
            OsStr::new(r#""C:\Lecturas niño\crabpdf.exe" -- "%1""#),
            exe
        ));
        assert!(owned_command(
            OsStr::new(r#""C:\Lecturas niño\crabpdf.exe" "%1""#),
            exe
        ));
        assert!(!owned_command(
            OsStr::new(r#""C:\Lecturas niño\crabpdf.exe" -- "%1" extra"#),
            exe
        ));
        assert!(!owned_command(
            OsStr::new(r#""C:\Otro\crabpdf.exe" -- "%1""#),
            exe
        ));
    }
}
