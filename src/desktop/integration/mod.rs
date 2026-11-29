//! System registration is desktop state, independent of the reading profile.
use std::io;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
pub(super) mod windows;
#[cfg(windows)]
use windows as platform;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    Check,
    Register,
    Remove,
    OpenSettings,
    RegisterAndOpenSettings,
    #[cfg(windows)]
    Repair,
}

#[derive(Clone, Copy)]
pub(crate) enum Registration {
    Current,
    Absent,
    Other,
}

pub(crate) struct Status {
    pub registration: Registration,
    pub default_pdf: Option<bool>,
    pub can_register: bool,
    pub can_remove: bool,
    pub can_open_settings: bool,
    #[cfg(windows)]
    pub registration_pending: bool,
    pub note: &'static str,
}

pub(crate) fn run(action: Action) -> io::Result<Status> {
    match action {
        Action::Check => (),
        Action::Register => platform::change(true)?,
        Action::Remove => platform::change(false)?,
        #[cfg(windows)]
        Action::Repair => platform::repair()?,
        Action::OpenSettings => platform::open_settings()?,
        Action::RegisterAndOpenSettings => {
            platform::change(true)?;
            platform::open_settings()?;
        }
    }
    platform::status()
}
