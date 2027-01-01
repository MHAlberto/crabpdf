use super::*;

use crabpdf_extension_api::TimerSpec;
use std::time::{Duration, Instant};

const PRESETS: &[(&str, u32, u32)] = &[("25 / 5", 25, 5), ("50 / 10", 50, 10), ("15 / 3", 15, 3)];
const LONG_BREAK_CYCLE: u64 = 4;

pub(super) struct Timer {
    pub(super) settings: TimerSpec,
    focus_minutes: u32,
    break_minutes: u32,
    auto_start: bool,
    remaining: Duration,
    deadline: Option<Instant>,
    resting: bool,
    completed: u64,
}

pub(super) struct Completion {
    pub(super) focus: bool,
    pub(super) message: &'static str,
}

impl Timer {
    pub(super) fn new(settings: TimerSpec) -> Self {
        let focus_minutes = settings.focus_minutes.clamp(1, 180);
        let break_minutes = settings.break_minutes.clamp(1, 60);
        Self {
            settings,
            focus_minutes,
            break_minutes,
            auto_start: false,
            remaining: Duration::from_secs(u64::from(focus_minutes) * 60),
            deadline: None,
            resting: false,
            completed: 0,
        }
    }

    fn is_long_break(&self) -> bool {
        self.resting && self.completed > 0 && self.completed.is_multiple_of(LONG_BREAK_CYCLE)
    }

    fn duration(&self) -> Duration {
        let minutes = if self.resting {
            if self.is_long_break() {
                (self.break_minutes * 3).min(45)
            } else {
                self.break_minutes
            }
        } else {
            self.focus_minutes
        };
        Duration::from_secs(u64::from(minutes) * 60)
    }

    fn apply_durations(&mut self, focus: u32, rest: u32) {
        self.focus_minutes = focus.clamp(5, 90);
        self.break_minutes = rest.clamp(1, 30);
        if !self.running() {
            self.remaining = self.duration();
        }
    }

    fn skip_phase(&mut self) {
        self.deadline = None;
        self.resting = !self.resting;
        self.remaining = self.duration();
    }

    pub(super) fn tick(&mut self, ctx: &egui::Context) -> Option<Completion> {
        let completion = self.advance(Instant::now());
        if completion.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if self.deadline.is_some() {
            ctx.request_repaint_after(self.remaining.min(Duration::from_secs(1)));
        }
        completion
    }

    fn advance(&mut self, now: Instant) -> Option<Completion> {
        self.remaining = self.deadline?.saturating_duration_since(now);
        if !self.remaining.is_zero() {
            return None;
        }
        self.deadline = None;
        let focus = !self.resting;
        self.resting = focus;
        if focus {
            self.completed = self.completed.saturating_add(1);
        }
        self.remaining = self.duration();
        if self.auto_start {
            self.deadline = Some(now + self.remaining);
        }
        Some(Completion {
            focus,
            message: if focus {
                if self.is_long_break() {
                    "4 enfoques completados. Descanso largo listo."
                } else {
                    "Pomodoro completado. El descanso está listo."
                }
            } else {
                "Descanso completado. Puedes iniciar otro enfoque."
            },
        })
    }

    pub(super) fn clock(&self) -> String {
        let secs = self.remaining.as_secs() + u64::from(self.remaining.subsec_nanos() != 0);
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    pub(super) fn phase(&self) -> &'static str {
        if self.is_long_break() {
            "Descanso largo"
        } else if self.resting {
            "Descanso"
        } else {
            "Enfoque"
        }
    }

    pub(super) fn running(&self) -> bool {
        self.deadline.is_some()
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        let colors = super::manager::palette(ui);
        let ring_color = if self.resting {
            Color32::from_rgb(64, 174, 114)
        } else {
            colors.accent
        };
        let duration = self.duration().as_secs_f32().max(1.0);
        let progress = (1.0 - self.remaining.as_secs_f32() / duration).clamp(0.0, 1.0);

        super::manager::card(ui, |ui| {
            ui.vertical_centered(|ui| {
                // Phase badge + 4-dot cycle progress
                let cycle_pos = (self.completed % LONG_BREAK_CYCLE) as usize;
                let filled_dots = if self.is_long_break() {
                    LONG_BREAK_CYCLE as usize
                } else {
                    cycle_pos
                };
                ui.horizontal(|ui| {
                    let dots: String = (0..LONG_BREAK_CYCLE as usize)
                        .map(|i| if i < filled_dots { '●' } else { '○' })
                        .collect::<Vec<_>>()
                        .chunks(1)
                        .map(|c| c[0].to_string())
                        .collect::<Vec<_>>()
                        .join(" ");
                    ui.label(
                        egui::RichText::new(self.phase())
                            .small()
                            .strong()
                            .color(ring_color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(dots).small().color(ring_color))
                            .on_hover_text("Progreso hacia el descanso largo (cada 4 enfoques)");
                    });
                });

                ui.add_space(4.0);
                let diameter = ui.available_width().clamp(112.0, 152.0);
                let (rect, dial) =
                    ui.allocate_exact_size(egui::Vec2::splat(diameter), egui::Sense::hover());
                let radius = diameter * 0.44;
                ui.painter()
                    .circle_stroke(rect.center(), radius, Stroke::new(5.5, colors.border));
                if progress > 0.0 {
                    let points: Vec<_> = (0..=64)
                        .map(|step| {
                            let angle = progress * std::f32::consts::TAU * step as f32 / 64.0
                                - std::f32::consts::FRAC_PI_2;
                            rect.center() + egui::vec2(angle.cos(), angle.sin()) * radius
                        })
                        .collect();
                    ui.painter()
                        .add(egui::Shape::line(points, Stroke::new(5.5, ring_color)));
                }
                let clock = self.clock();
                dial.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Label,
                        true,
                        format!("{} {clock}", self.phase()),
                    )
                });
                ui.painter().text(
                    rect.center() - egui::vec2(0.0, 8.0),
                    egui::Align2::CENTER_CENTER,
                    clock,
                    egui::FontId::monospace(31.0),
                    ui.visuals().text_color(),
                );
                ui.painter().text(
                    rect.center() + egui::vec2(0.0, 19.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{:.0} %", progress * 100.0),
                    egui::FontId::proportional(11.5),
                    colors.muted,
                );
                ui.add_space(8.0);
                let action = if self.deadline.is_some() {
                    "Pausar"
                } else if self.remaining < self.duration() {
                    "Continuar"
                } else if self.resting {
                    "Iniciar descanso"
                } else {
                    "Iniciar enfoque"
                };
                if super::manager::primary(ui, true, action).clicked() {
                    let now = Instant::now();
                    if let Some(deadline) = self.deadline.take() {
                        self.remaining = deadline.saturating_duration_since(now);
                    } else {
                        self.deadline = Some(now + self.remaining);
                    }
                    ui.ctx().request_repaint();
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            progress > 0.0 || self.running(),
                            egui::Button::new("Reiniciar").small(),
                        )
                        .clicked()
                    {
                        self.remaining = self.duration();
                        self.deadline = None;
                    }
                    if ui
                        .add(egui::Button::new("Saltar fase").small())
                        .on_hover_text("Alternar entre enfoque y descanso")
                        .clicked()
                    {
                        self.skip_phase();
                    }
                });
            });
        });

        ui.add_space(6.0);
        super::manager::card(ui, |ui| {
            ui.label(egui::RichText::new("Ritmo de sesiones").small().strong());
            ui.horizontal_wrapped(|ui| {
                for &(name, focus, rest) in PRESETS {
                    let selected = self.focus_minutes == focus && self.break_minutes == rest;
                    if ui
                        .add_enabled(
                            !self.running(),
                            egui::Button::new(name).selected(selected).small(),
                        )
                        .clicked()
                    {
                        self.apply_durations(focus, rest);
                    }
                }
            });
            ui.add_enabled_ui(!self.running(), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Enfoque").small().color(colors.muted));
                    let mut focus = self.focus_minutes;
                    if ui
                        .add(egui::DragValue::new(&mut focus).range(5..=90).suffix(" m"))
                        .changed()
                    {
                        self.apply_durations(focus, self.break_minutes);
                    }
                    ui.label(egui::RichText::new("Descanso").small().color(colors.muted));
                    let mut rest = self.break_minutes;
                    if ui
                        .add(egui::DragValue::new(&mut rest).range(1..=30).suffix(" m"))
                        .changed()
                    {
                        self.apply_durations(self.focus_minutes, rest);
                    }
                });
            });
            ui.checkbox(
                &mut self.auto_start,
                egui::RichText::new("Iniciar siguiente fase automáticamente").small(),
            );
            ui.label(
                egui::RichText::new(format!(
                    "Enfoques completados hoy en esta ventana: {}",
                    self.completed
                ))
                .small()
                .color(colors.muted),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_focus_moves_to_a_stopped_break_and_counts_once() {
        let mut timer = Timer::new(TimerSpec {
            focus_minutes: 25,
            break_minutes: 5,
        });
        let now = Instant::now();
        assert_eq!(timer.clock(), "25:00");
        timer.deadline = Some(now);
        assert!(timer.advance(now).unwrap().focus);
        assert_eq!(timer.clock(), "05:00");
        assert_eq!(timer.completed, 1);
        assert!(!timer.running());
        assert!(timer.advance(now).is_none());
        timer.deadline = Some(now);
        assert!(!timer.advance(now).unwrap().focus);
        assert_eq!(timer.clock(), "25:00");
        assert_eq!(timer.completed, 1);
    }

    #[test]
    fn presets_and_skip_phase_update_remaining_cleanly() {
        let mut timer = Timer::new(TimerSpec {
            focus_minutes: 25,
            break_minutes: 5,
        });
        timer.apply_durations(50, 10);
        assert_eq!(timer.clock(), "50:00");
        timer.skip_phase();
        assert_eq!(timer.phase(), "Descanso");
        assert_eq!(timer.clock(), "10:00");
    }
}
