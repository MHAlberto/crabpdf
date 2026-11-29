use crate::desktop::extensions::Repository;
use eframe::egui;
use std::{io, path::Path, sync::mpsc};

#[derive(Default)]
pub(super) struct StorageControls {
    bytes: Option<u64>,
    pending: Option<mpsc::Receiver<io::Result<u64>>>,
    error: Option<String>,
    confirm: bool,
}

impl StorageControls {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, data: &Path) {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(Ok(bytes)) => {
                    self.bytes = Some(bytes);
                    self.pending = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error.to_string());
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("No se pudo consultar el almacenamiento.".into());
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.bytes.is_none() && self.pending.is_none() && self.error.is_none() {
            self.request(ui.ctx(), data, false);
        }
        ui.strong("Modelo OCR de ecuaciones");
        if self.pending.is_some() {
            ui.spinner();
            return;
        }
        if let Some(error) = &self.error {
            ui.label(egui::RichText::new(error).color(ui.visuals().error_fg_color));
        }
        if let Some(bytes) = self.bytes {
            if bytes == 0 {
                ui.weak("Sin archivos del modelo en este perfil.");
            } else {
                ui.label(format!(
                    "{:.2} MiB en este perfil",
                    bytes as f64 / 1_048_576.0
                ));
                if self.confirm {
                    ui.label(
                        "La extensión podrá volver a descargar el modelo cuando lo necesites.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Confirmar eliminación del modelo").clicked() {
                            self.confirm = false;
                            self.request(ui.ctx(), data, true);
                        }
                        if ui.button("Cancelar").clicked() {
                            self.confirm = false;
                        }
                    });
                } else if ui.button("Eliminar archivos del modelo…").clicked() {
                    self.confirm = true;
                }
            }
        }
        if self.pending.is_none() && ui.button("Volver a consultar el espacio").clicked() {
            self.request(ui.ctx(), data, false);
        }
    }

    fn request(&mut self, ctx: &egui::Context, data: &Path, remove: bool) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let repository = Repository::new(data);
        self.error = None;
        match std::thread::Builder::new()
            .name("crabpdf-storage".into())
            .spawn(move || {
                let result = (|| {
                    if remove {
                        repository.remove_math_model()?;
                    }
                    repository.math_model_usage()
                })();
                let _ = tx.send(result);
                ctx.request_repaint();
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}
