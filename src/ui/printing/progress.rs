//! Bottom footer and active print job progress / cancellation bar.
use super::super::theme;
use crate::config::Theme;
use crate::desktop::printing::PrintJobStatus;
use crabpdf_application::printing::{ExecutionBackend, PrintJobState, PrintPlan};
use eframe::egui::{self, RichText, Stroke};

pub(super) struct FooterActions {
    pub start_print: bool,
    pub cancel_job: bool,
    pub close_dialog: bool,
}

pub(super) fn show_footer(
    ui: &mut egui::Ui,
    plan: Option<&PrintPlan>,
    active_job: Option<&PrintJobStatus>,
    snapshot_pending: bool,
    message: Option<&str>,
    can_print: bool,
) -> FooterActions {
    let colors = theme::palette(if ui.visuals().dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    });
    let mut actions = FooterActions {
        start_print: false,
        cancel_job: false,
        close_dialog: false,
    };

    ui.separator();

    if let Some(job) = active_job {
        ui.horizontal(|ui| {
            if job.state.is_active() {
                ui.spinner();
            }
            ui.label(RichText::new(&job.detail).strong());
            if let Some(os_id) = &job.os_job_id {
                ui.label(
                    RichText::new(format!("ID: {os_id}"))
                        .small()
                        .color(colors.muted),
                );
            }
            if job.peak_band_bytes > 0 {
                let mib = job.peak_band_bytes as f64 / (1024.0 * 1024.0);
                ui.label(
                    RichText::new(format!("Buffer pico: {mib:.1} MiB"))
                        .small()
                        .color(colors.muted),
                );
            }
        });
        if job.state.is_active() && job.progress_total > 0 {
            let frac = (job.progress_current as f32 / job.progress_total as f32).clamp(0.0, 1.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_height(6.0)
                    .text(format!("{}/{}", job.progress_current, job.progress_total)),
            );
        }
        ui.add_space(4.0);
    } else if snapshot_pending {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Creando instantánea consistente del documento…");
        });
        ui.add_space(4.0);
    } else if let Some(msg) = message {
        ui.label(RichText::new(msg).small().color(colors.accent));
        ui.add_space(4.0);
    }

    ui.horizontal(|ui| {
        if let Some(p) = plan {
            let pages_word = if p.selected_pages.len() == 1 {
                "página"
            } else {
                "páginas"
            };
            let sheets_word = if p.total_physical_sheets_with_copies == 1 {
                "hoja"
            } else {
                "hojas"
            };
            ui.label(
                RichText::new(format!(
                    "{} {pages_word} · {} {sheets_word} estimadas",
                    p.selected_pages.len(),
                    p.total_physical_sheets_with_copies
                ))
                .strong(),
            );
            ui.label(
                RichText::new(format!("· {}", p.backend.label()))
                    .small()
                    .color(colors.muted),
            );
        } else {
            ui.label(
                RichText::new("Ajusta los parámetros para preparar el plan.")
                    .small()
                    .color(colors.muted),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let job_active = active_job.is_some_and(|j| j.state.is_active()) || snapshot_pending;
            if job_active {
                let cancelling = active_job.is_some_and(|j| j.state == PrintJobState::Cancelling);
                if ui
                    .add_enabled(!cancelling, egui::Button::new("Cancelar trabajo"))
                    .clicked()
                {
                    actions.cancel_job = true;
                }
            } else {
                let primary_label = if plan.is_some_and(|p| p.backend == ExecutionBackend::SavePdf)
                {
                    "Guardar PDF…"
                } else {
                    "Imprimir"
                };
                let print_btn =
                    egui::Button::new(RichText::new(primary_label).strong().color(colors.accent))
                        .fill(colors.accent.gamma_multiply(0.12))
                        .stroke(Stroke::new(1.0, colors.accent));
                if ui.add_enabled(can_print, print_btn).clicked() {
                    actions.start_print = true;
                }
                if ui.button("Cancelar").clicked() {
                    actions.close_dialog = true;
                }
            }
        });
    });

    actions
}
