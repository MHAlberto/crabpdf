use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum GuideStyle {
    #[default]
    Band,
    Ruler,
    FocusMask,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum GuideTint {
    #[default]
    Accent,
    Amber,
    Green,
    Blue,
    Neutral,
}

impl GuideTint {
    const ALL: &[(Self, &str)] = &[
        (Self::Accent, "Tema"),
        (Self::Amber, "Ámbar"),
        (Self::Green, "Verde"),
        (Self::Blue, "Azul"),
        (Self::Neutral, "Gris"),
    ];

    fn color(self, ui: &egui::Ui) -> Color32 {
        match self {
            Self::Accent => super::manager::palette(ui).accent,
            Self::Amber => Color32::from_rgb(235, 178, 52),
            Self::Green => Color32::from_rgb(68, 176, 114),
            Self::Blue => Color32::from_rgb(78, 148, 240),
            Self::Neutral => Color32::from_rgb(142, 150, 162),
        }
    }
}

pub(super) struct ReadingGuide {
    visible: bool,
    style: GuideStyle,
    tint: GuideTint,
    follow_pointer: bool,
    position: f32,
    height: f32,
    opacity: f32,
}

impl Default for ReadingGuide {
    fn default() -> Self {
        Self {
            visible: false,
            style: GuideStyle::Band,
            tint: GuideTint::Accent,
            follow_pointer: false,
            position: 0.38,
            height: 28.0,
            opacity: 0.20,
        }
    }
}

impl Extensions {
    pub(in crate::ui) fn paint_reading_guide(&self, ui: &egui::Ui, page: Rect) {
        if self.guide.visible
            && !self.selecting
            && self
                .inventory
                .packages
                .iter()
                .any(|p| p.enabled && p.manifest.panel == Some(HostPanel::ReadingGuide))
        {
            self.guide.paint(ui, page);
        }
    }
}

impl ReadingGuide {
    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        let colors = super::manager::palette(ui);
        super::manager::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.visible,
                    egui::RichText::new("Activar guía").strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Restablecer").clicked() {
                        let visible = self.visible;
                        *self = Self {
                            visible,
                            ..Self::default()
                        };
                    }
                });
            });
            ui.add_space(4.0);
            ui.add_enabled_ui(self.visible, |ui| {
                ui.label(
                    egui::RichText::new("Modo visual")
                        .small()
                        .color(colors.muted),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.style, GuideStyle::Band, "Franja");
                    ui.selectable_value(&mut self.style, GuideStyle::Ruler, "Regla");
                    ui.selectable_value(&mut self.style, GuideStyle::FocusMask, "Enfoque oscuro");
                });
                ui.add_space(4.0);
                ui.checkbox(&mut self.follow_pointer, "Seguir puntero del ratón");
                if !self.follow_pointer {
                    ui.add(
                        egui::Slider::new(&mut self.position, 0.08..=0.92)
                            .custom_formatter(|value, _| format!("{:.0} %", value * 100.0))
                            .text("Posición"),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("▲ Subir").clicked() {
                            self.position = (self.position - 0.03).max(0.08);
                        }
                        if ui.small_button("▼ Bajar").clicked() {
                            self.position = (self.position + 0.03).min(0.92);
                        }
                    });
                }
                if self.style != GuideStyle::Ruler {
                    ui.add(
                        egui::Slider::new(&mut self.height, 14.0..=96.0)
                            .suffix(" pt")
                            .text("Altura"),
                    );
                }
                ui.add(
                    egui::Slider::new(&mut self.opacity, 0.10..=0.75)
                        .custom_formatter(|value, _| format!("{:.0} %", value * 100.0))
                        .text("Intensidad"),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Color").small().color(colors.muted));
                ui.horizontal_wrapped(|ui| {
                    for &(tint, name) in GuideTint::ALL {
                        let swatch = tint.color(ui);
                        let selected = self.tint == tint;
                        let button =
                            egui::Button::new(egui::RichText::new(format!("● {name}")).small())
                                .selected(selected)
                                .stroke(if selected {
                                    Stroke::new(1.5, swatch)
                                } else {
                                    Stroke::new(1.0, colors.border)
                                });
                        if ui.add(button).clicked() {
                            self.tint = tint;
                        }
                    }
                });
            });
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(match self.style {
                GuideStyle::Band => "Resalta la línea actual sin perder el contexto del párrafo.",
                GuideStyle::Ruler => "Dibuja una regla fina de apoyo bajo la línea que lees.",
                GuideStyle::FocusMask => {
                    "Atenúa el texto superior e inferior para mantener el enfoque en la franja."
                }
            })
            .small()
            .color(colors.muted),
        );
    }

    fn paint(&self, ui: &egui::Ui, page: Rect) {
        let clip = ui.clip_rect();
        let y = if self.follow_pointer
            && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
            && clip.contains(pointer)
        {
            pointer.y
        } else {
            clip.top() + clip.height() * self.position
        };
        let accent = self.tint.color(ui);
        let painter = ui.painter();
        match self.style {
            GuideStyle::Ruler => {
                let y = y.clamp(page.top(), page.bottom());
                if clip.y_range().contains(y) {
                    let alpha = (self.opacity * 1.25).clamp(0.2, 0.95);
                    painter.hline(
                        page.x_range(),
                        y,
                        Stroke::new(2.0, accent.linear_multiply(alpha)),
                    );
                }
            }
            GuideStyle::Band => {
                let band = Rect::from_min_max(
                    egui::pos2(page.left(), y - self.height * 0.5),
                    egui::pos2(page.right(), y + self.height * 0.5),
                )
                .intersect(page)
                .intersect(clip);
                if band.is_positive() {
                    painter.rect_filled(band, 0, accent.linear_multiply(self.opacity * 0.8));
                    let edge =
                        Stroke::new(1.0, accent.linear_multiply((self.opacity + 0.35).min(0.9)));
                    painter.hline(band.x_range(), band.top(), edge);
                    painter.hline(band.x_range(), band.bottom(), edge);
                }
            }
            GuideStyle::FocusMask => {
                let band_top = (y - self.height * 0.5).clamp(page.top(), page.bottom());
                let band_bottom = (y + self.height * 0.5).clamp(page.top(), page.bottom());
                let scrim_alpha = (self.opacity * 220.0).round().clamp(30.0, 195.0) as u8;
                let scrim = Color32::from_black_alpha(scrim_alpha);
                let top_rect = Rect::from_min_max(page.min, egui::pos2(page.right(), band_top))
                    .intersect(clip);
                let bottom_rect =
                    Rect::from_min_max(egui::pos2(page.left(), band_bottom), page.max)
                        .intersect(clip);
                if top_rect.is_positive() {
                    painter.rect_filled(top_rect, 0, scrim);
                }
                if bottom_rect.is_positive() {
                    painter.rect_filled(bottom_rect, 0, scrim);
                }
                let edge = Stroke::new(1.25, accent.linear_multiply(0.8));
                if clip.y_range().contains(band_top) {
                    painter.hline(page.x_range(), band_top, edge);
                }
                if clip.y_range().contains(band_bottom) {
                    painter.hline(page.x_range(), band_bottom, edge);
                }
            }
        }
    }
}
