use crate::desktop::updates::{
    self, Installed, Package, UnavailableReason, UnavailableUpdate, Update,
};
use eframe::egui;
use std::{sync::mpsc, thread};

#[derive(Default)]
pub(super) struct UpdateDialog {
    open: bool,
    package: Option<Package>,
    unavailable: Option<UnavailableUpdate>,
    status: Status,
}

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Working(&'static str, mpsc::Receiver<Result<Status, String>>),
    Checked(updates::UpdateCheck),
    Current,
    Available(Update),
    Installed,
    ClosingForInstaller,
    Unsupported,
    Error(String),
}

impl UpdateDialog {
    pub fn open(&mut self, ctx: &egui::Context) {
        self.open = true;
        if matches!(
            self.status,
            Status::Idle | Status::Current | Status::Error(_)
        ) {
            self.check(ctx);
        }
    }

    fn check(&mut self, ctx: &egui::Context) {
        self.unavailable = None;
        self.package = Package::detect();
        let Some(package) = self.package else {
            self.status = Status::Unsupported;
            return;
        };
        self.start(ctx, "Consultando las versiones de GitHub…", move || {
            updates::check_details(package).map(Status::Checked)
        });
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        work: impl FnOnce() -> Result<Status, String> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let spawn = thread::Builder::new()
            .name("crabpdf-update".into())
            .spawn(move || {
                let _ = sender.send(work());
                ctx.request_repaint();
            });
        self.status = match spawn {
            Ok(_) => Status::Working(label, receiver),
            Err(error) => Status::Error(format!("No se pudo iniciar la actualización. {error}")),
        };
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let Status::Working(_, receiver) = &self.status else {
            return;
        };
        self.status = match receiver.try_recv() {
            Ok(Ok(Status::Checked(check))) => {
                self.unavailable = check.unavailable;
                check.available.map_or(Status::Current, Status::Available)
            }
            Ok(Ok(status)) => status,
            Ok(Err(error)) => Status::Error(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Status::Error("Se interrumpió la actualización.".into())
            }
        };
        if matches!(self.status, Status::ClosingForInstaller) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut install = false;
        let mut retry = false;
        egui::Window::new("Actualizaciones de CrabPDF")
            .collapsible(false)
            .resizable(false)
            .default_width(395.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(concat!("Versión en uso: ", env!("CARGO_PKG_VERSION")));
                if let Some(package) = self.package {
                    ui.weak(package.description());
                }
                if let Some(issue) = &self.unavailable {
                    let message = match issue.reason {
                        UnavailableReason::MissingPackage => "aún no tiene un paquete para esta instalación.",
                        UnavailableReason::InvalidPackage => "tiene un paquete que no se pudo verificar.",
                    };
                    ui.label(format!("CrabPDF {} {message}", issue.version));
                    let url = format!("{}/tag/v{}", updates::RELEASES, issue.version);
                    if ui.link("Ver publicación").on_hover_text(&url).clicked() {
                        let _ = crate::desktop::shell::open_external_url(&url);
                    }
                }
                ui.add_space(6.0);
                match &self.status {
                    Status::Working(label, _) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(*label);
                        });
                    }
                    Status::Current => {
                        if self.unavailable.is_none() {
                            ui.label("Tienes la última versión publicada para este paquete.");
                        }
                        retry = ui.button("Volver a buscar").clicked();
                    }
                    Status::Available(update) => {
                        ui.label(format!("CrabPDF {} está disponible.", update.version));
                        let notes_url = update.notes_url();
                        if ui
                            .link("Ver notas de la versión")
                            .on_hover_text(&notes_url)
                            .clicked()
                        {
                            let _ = crate::desktop::shell::open_external_url(&notes_url);
                        }
                        if update.package.can_install() {
                            ui.label(match update.package {
                                Package::Debian => "La instalación conserva tus datos y pide autorización de administrador.",
                                _ => "CrabPDF guardará tu sesión y se cerrará al abrir el instalador.",
                            });
                            install = ui.button("Descargar e instalar").clicked();
                        } else {
                            ui.label("Extrae la nueva versión en una carpeta aparte y ábrela desde allí.");
                            let download_url = update.download_url();
                            if ui
                                .link("Descargar paquete portable")
                                .on_hover_text(&download_url)
                                .clicked()
                            {
                                let _ = crate::desktop::shell::open_external_url(&download_url);
                            }
                        }
                    }
                    Status::Installed => {
                        ui.label("Actualización instalada. Cierra y vuelve a abrir CrabPDF para usarla.");
                        if ui.button("Cerrar CrabPDF").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Status::Error(error) => {
                        ui.label(error);
                        retry = ui.button("Volver a buscar").clicked();
                        if ui
                            .link("Abrir descargas de GitHub")
                            .on_hover_text(updates::RELEASES)
                            .clicked()
                        {
                            let _ = crate::desktop::shell::open_external_url(updates::RELEASES);
                        }
                    }
                    Status::Unsupported => {
                        ui.label("Consulta los paquetes disponibles para tu plataforma.");
                        if ui
                            .link("Abrir descargas de GitHub")
                            .on_hover_text(updates::RELEASES)
                            .clicked()
                        {
                            let _ = crate::desktop::shell::open_external_url(updates::RELEASES);
                        }
                    }
                    Status::Idle | Status::Checked(_) | Status::ClosingForInstaller => {}
                }
            });
        self.open = open;
        if install && let Status::Available(update) = std::mem::take(&mut self.status) {
            self.start(ctx, "Descargando, verificando e instalando…", move || {
                updates::install(&update).map(|installed| match installed {
                    Installed::WindowsInstaller => Status::ClosingForInstaller,
                    Installed::DebianPackage => Status::Installed,
                })
            });
        }
        if retry {
            self.check(ctx);
        }
    }
}
