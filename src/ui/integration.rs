use crate::desktop::integration::{self, Action, Registration, Status};
use eframe::egui;
use std::{io, sync::mpsc};

#[derive(Default)]
pub(super) struct IntegrationControls {
    status: Option<Status>,
    pending: Option<mpsc::Receiver<(io::Result<Status>, bool)>>,
    error: Option<String>,
    confirm_registration: bool,
    awaiting_focus: Option<bool>,
}

impl IntegrationControls {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui) {
        self.receive();
        if let Some(left) = self.awaiting_focus.as_mut() {
            let focused = ui
                .ctx()
                .input(|input| input.viewport().focused.unwrap_or(true));
            *left |= !focused;
            if focused && *left && self.pending.is_none() {
                self.awaiting_focus = None;
                self.request(Action::Check, ui.ctx());
            }
        }
        if self.status.is_none() && self.pending.is_none() && self.error.is_none() {
            self.request(Action::Check, ui.ctx());
        }
        if let Some(status) = &self.status {
            ui.label(match status.registration {
                Registration::Current => "Registro de documentos: activo para esta copia.",
                Registration::Absent => "Registro de documentos: esta copia no está registrada.",
                Registration::Other => {
                    "Registro de documentos: pertenece a otra copia o aplicación."
                }
            });
            ui.label(match status.default_pdf {
                Some(true) => "Lector PDF predeterminado: esta copia de CrabPDF.",
                Some(false) => "Lector PDF predeterminado: otra aplicación o copia.",
                None => "Lector PDF predeterminado: el sistema no informó un estado concluyente.",
            });
            ui.weak(status.note);
            #[cfg(windows)]
            if status.registration_pending {
                ui.label("CrabPDF está instalado. Falta completar el registro de archivos.");
            }
            #[cfg(target_os = "linux")]
            if !status.can_open_settings {
                ui.weak("Para elegir el lector predeterminado, abre las propiedades de un PDF en tu gestor de archivos.");
            }
        }
        if let Some(error) = &self.error {
            ui.label(egui::RichText::new(error).color(ui.visuals().error_fg_color));
        }

        let mut selected = None;
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Consultar estado").clicked() {
                    selected = Some(Action::Check);
                }
                if let Some(status) = &self.status {
                    #[cfg(windows)]
                    if status.registration_pending && ui.button("Reparar registro").clicked() {
                        selected = Some(Action::Repair);
                    }
                    if status.can_open_settings && ui.button("Elegir CrabPDF como lector PDF…").clicked() {
                        if status.can_register {
                            self.confirm_registration = true;
                        } else {
                            selected = Some(Action::OpenSettings);
                        }
                    }
                    if !status.can_open_settings && status.can_register
                        && ui.button("Registrar asociaciones").clicked()
                    {
                        selected = Some(Action::Register);
                    }
                    if status.can_remove && ui.button("Retirar asociaciones").clicked() {
                        selected = Some(Action::Remove);
                    }
                }
            });
            if self.confirm_registration {
                ui.label("CrabPDF debe registrarse para aparecer entre las opciones. Elige el lector desde la configuración del sistema.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Registrar y abrir Configuración").clicked() {
                        selected = Some(Action::RegisterAndOpenSettings);
                    }
                    if ui.button("Cancelar").clicked() {
                        self.confirm_registration = false;
                    }
                });
            }
        });
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Consultando integración con el sistema…");
            });
        }
        if let Some(action) = selected {
            self.confirm_registration = false;
            if matches!(
                action,
                Action::OpenSettings | Action::RegisterAndOpenSettings
            ) {
                self.awaiting_focus = Some(false);
            }
            self.request(action, ui.ctx());
        }
    }

    fn request(&mut self, action: Action, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        self.error = None;
        let worker = std::thread::Builder::new()
            .name("crabpdf-system-integration".into())
            .spawn(move || {
                let result = integration::run(action);
                let _ = sender.send((result, matches!(action, Action::Check)));
                repaint.request_repaint();
            });
        match worker {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.error = Some(format!("No se pudo iniciar la consulta. {error}")),
        }
    }

    fn receive(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok((Ok(status), _)) => {
                self.status = Some(status);
                self.error = None;
            }
            Ok((Err(error), checking)) => {
                if !checking {
                    // An action can fail after writing its registration. Refresh for
                    // the resulting state before presenting another action.
                    self.status = None;
                }
                self.awaiting_focus = None;
                self.error = Some(error.to_string());
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("No se recibió el estado de integración.".into());
            }
            Err(mpsc::TryRecvError::Empty) => return,
        }
        self.pending = None;
    }
}
