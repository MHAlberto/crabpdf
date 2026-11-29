//! Desktop-only presentation metadata, native dialogs and child windows.
pub mod bootstrap;
pub mod command_meta;
pub mod dialogs;
mod downloads;
pub mod extensions;
#[cfg(any(windows, target_os = "linux"))]
pub mod integration;
pub mod shell;
pub mod updates;

pub(crate) mod printing;

#[cfg(any(windows, unix))]
pub mod instance;
