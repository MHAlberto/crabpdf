use super::*;

use crabpdf_application::profile::ReadingTotals;
use std::time::{Duration, Instant};

const SAMPLE_VISIBLE: Duration = Duration::from_secs(2);
const SAMPLE_BACKGROUND: Duration = Duration::from_secs(15);
const SAVE_INTERVAL: Duration = Duration::from_secs(30);
const GOAL_PRESETS: &[u64] = &[15, 30, 45, 60, 90];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    Document,
    Session,
    History,
}

pub(super) struct Statistics {
    pub(super) current: Option<(DocumentId, usize)>,
    pub(super) current_total_pages: usize,
    previous: Option<(DocumentId, Instant)>,
    last_page: Option<(DocumentId, usize)>,
    by_document: BTreeMap<DocumentId, ReadingTotals>,
    session: ReadingTotals,
    goal_minutes: u64,
    save_at: Option<Instant>,
    scope: Scope,
}

impl Default for Statistics {
    fn default() -> Self {
        Self {
            current: None,
            current_total_pages: 0,
            previous: None,
            last_page: None,
            by_document: BTreeMap::new(),
            session: ReadingTotals::default(),
            goal_minutes: 30,
            save_at: None,
            scope: Scope::Document,
        }
    }
}

impl Statistics {
    pub(super) fn sample(
        &mut self,
        ctx: &egui::Context,
        current: Option<(DocumentId, usize, usize)>,
        focused: bool,
        panel_visible: bool,
        focus_sessions: u64,
        totals: &mut ReadingTotals,
    ) -> bool {
        let now = Instant::now();
        let interval = if panel_visible {
            SAMPLE_VISIBLE
        } else {
            SAMPLE_BACKGROUND
        };
        let active = current.map(|(id, page, _)| (id, page));
        self.current = active;
        self.current_total_pages = current.map_or(0, |(_, _, total)| total);
        self.record(
            now,
            active.filter(|_| focused),
            interval,
            focus_sessions,
            totals,
        );
        if active.is_some() && focused {
            ctx.request_repaint_after(interval);
        }
        if let Some(due) = self.save_at {
            if due <= now {
                self.save_at = None;
                return true;
            }
            ctx.request_repaint_after(due - now);
        }
        false
    }

    fn record(
        &mut self,
        now: Instant,
        active: Option<(DocumentId, usize)>,
        interval: Duration,
        focus_sessions: u64,
        totals: &mut ReadingTotals,
    ) {
        let previous = self.previous.take();
        let mut changed = focus_sessions > 0;
        if let Some((id, page)) = active {
            let elapsed = previous
                .filter(|(previous_id, _)| *previous_id == id)
                .map_or(Duration::ZERO, |(_, since)| {
                    now.saturating_duration_since(since)
                        .min(interval + Duration::from_secs(1))
                });
            let ms = elapsed.as_millis() as u64;
            let remainder = elapsed - Duration::from_millis(ms);
            let visit = u64::from(self.last_page != Some((id, page)));
            self.last_page = Some((id, page));
            self.previous = Some((id, now - remainder));
            changed |= ms > 0 || visit > 0;
            if changed {
                for total in [
                    self.by_document.entry(id).or_default(),
                    &mut self.session,
                    &mut *totals,
                ] {
                    total.milliseconds = total.milliseconds.saturating_add(ms);
                    total.page_visits = total.page_visits.saturating_add(visit);
                }
            }
        }
        for total in [&mut self.session, totals] {
            total.focus_sessions = total.focus_sessions.saturating_add(focus_sessions);
        }
        if changed {
            self.save_at.get_or_insert(now + SAVE_INTERVAL);
        }
    }

    pub(super) fn has_pending_save(&self) -> bool {
        self.save_at.is_some()
    }

    pub(super) fn forget(&mut self, id: DocumentId) {
        self.by_document.remove(&id);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, history: ReadingTotals) {
        let colors = super::manager::palette(ui);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.scope, Scope::Document, "Documento");
            ui.selectable_value(&mut self.scope, Scope::Session, "Sesión");
            ui.selectable_value(&mut self.scope, Scope::History, "Historial");
        });
        ui.add_space(6.0);
        let totals = match self.scope {
            Scope::Document => {
                let Some((id, page)) = self.current else {
                    super::manager::card(ui, |ui| {
                        ui.label("Abre un documento para consultar su actividad.");
                    });
                    return;
                };
                if self.current_total_pages > 0 {
                    let pct = ((page + 1) as f32 / self.current_total_pages as f32).clamp(0.0, 1.0);
                    super::manager::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Página {} de {}",
                                    page + 1,
                                    self.current_total_pages
                                ))
                                .small()
                                .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{:.0} %", pct * 100.0))
                                            .small()
                                            .monospace()
                                            .color(colors.accent),
                                    );
                                },
                            );
                        });
                        ui.add(egui::ProgressBar::new(pct).desired_height(6.0));
                    });
                    ui.add_space(6.0);
                }
                self.by_document.get(&id).copied().unwrap_or_default()
            }
            Scope::Session => self.session,
            Scope::History => history,
        };

        let reading_time = format_duration(totals.milliseconds / 1000);
        let pace = if totals.page_visits > 0 && totals.milliseconds >= 1000 {
            let secs_per_page = (totals.milliseconds / 1000) / totals.page_visits;
            format!("{}/pág", format_duration(secs_per_page.max(1)))
        } else {
            "—".into()
        };

        // 2-column KPI metric grid
        let half = ((ui.available_width() - 8.0) * 0.5).max(96.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            kpi_card(ui, half, "Tiempo activo", &reading_time, colors.accent);
            kpi_card(
                ui,
                half,
                "Páginas vistas",
                &totals.page_visits.to_string(),
                ui.visuals().text_color(),
            );
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            kpi_card(ui, half, "Ritmo medio", &pace, ui.visuals().text_color());
            if self.scope == Scope::Document {
                let eta = self.estimate_remaining(totals);
                kpi_card(ui, half, "Restante est.", &eta, colors.muted);
            } else {
                kpi_card(
                    ui,
                    half,
                    "Enfoques",
                    &totals.focus_sessions.to_string(),
                    Color32::from_rgb(64, 174, 114),
                );
            }
        });

        // Session goal bar
        if self.scope == Scope::Session {
            ui.add_space(6.0);
            super::manager::card(ui, |ui| {
                let goal_ms = (self.goal_minutes * 60 * 1000).max(1);
                let progress = (self.session.milliseconds as f32 / goal_ms as f32).clamp(0.0, 1.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Meta de sesión").small().strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{:.0} %", progress * 100.0))
                                .small()
                                .monospace()
                                .color(colors.accent),
                        );
                    });
                });
                ui.add(egui::ProgressBar::new(progress).desired_height(6.0));
                ui.horizontal_wrapped(|ui| {
                    for &minutes in GOAL_PRESETS {
                        if ui
                            .add(
                                egui::Button::new(format!("{minutes}m"))
                                    .selected(self.goal_minutes == minutes)
                                    .small(),
                            )
                            .clicked()
                        {
                            self.goal_minutes = minutes;
                        }
                    }
                    if ui
                        .add_enabled(
                            self.session.milliseconds > 0 || self.session.page_visits > 0,
                            egui::Button::new("Reiniciar").small(),
                        )
                        .on_hover_text("Reinicia solo los contadores de esta sesión")
                        .clicked()
                    {
                        self.session = ReadingTotals::default();
                    }
                });
            });
        }

        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Solo cuenta el tiempo con la ventana activa. El historial se guarda localmente.",
            )
            .small()
            .color(colors.muted),
        );
    }

    fn estimate_remaining(&self, totals: ReadingTotals) -> String {
        let Some((_, page)) = self.current else {
            return "—".into();
        };
        let left = self.current_total_pages.saturating_sub(page + 1);
        if left == 0 {
            return "Final".into();
        }
        if totals.page_visits == 0 || totals.milliseconds < 5_000 {
            return "—".into();
        }
        let secs_per_page = (totals.milliseconds as f64 / 1000.0) / totals.page_visits as f64;
        format_duration((secs_per_page * left as f64).round() as u64)
    }
}

fn format_duration(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{} h {:02} m", seconds / 3600, seconds % 3600 / 60)
    } else if seconds >= 60 {
        format!("{} m {:02} s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds} s")
    }
}

fn kpi_card(ui: &mut egui::Ui, width: f32, label: &str, value: &str, accent: Color32) {
    let colors = super::manager::palette(ui);
    egui::Frame::new()
        .fill(colors.canvas)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(60.0));
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(label).small().color(colors.muted));
                ui.label(
                    egui::RichText::new(value)
                        .size(16.0)
                        .monospace()
                        .strong()
                        .color(accent),
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_distinct_visits_and_excludes_time_without_a_focused_document() {
        let mut stats = Statistics::default();
        let mut history = ReadingTotals::default();
        let now = Instant::now();
        for (seconds, active, focus) in [
            (0, Some((1, 0)), 0),
            (2, Some((1, 1)), 0),
            (3, None, 1),
            (20, Some((1, 1)), 0),
            (22, Some((1, 1)), 0),
            (23, Some((2, 0)), 0),
        ] {
            stats.record(
                now + Duration::from_secs(seconds),
                active,
                SAMPLE_VISIBLE,
                focus,
                &mut history,
            );
        }
        assert_eq!(history.milliseconds, 4_000);
        assert_eq!(history.page_visits, 3);
        assert_eq!(history.focus_sessions, 1);
        assert_eq!(stats.by_document[&1].page_visits, 2);
        assert_eq!(stats.session, history);
    }
}
