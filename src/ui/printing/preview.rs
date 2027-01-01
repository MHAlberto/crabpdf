//! Left panel of the print dialog: reactive physical sheet preview, sheet navigation,
//! zoom controls, printable-area/margin/gutter guides, and duplex front/back badge.
use super::super::theme;
use crate::config::Theme;
use crabpdf_application::printing::{PrintPlan, SheetFace, SheetFaceSide};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PreviewZoom {
    Fit,
    Percent(f32),
}

impl PreviewZoom {
    pub(super) fn label(self) -> String {
        match self {
            Self::Fit => "Ajustar".into(),
            Self::Percent(p) => format!("{p:.0} %"),
        }
    }
}

pub(super) struct PreviewPanelState {
    pub current_face: usize,
    pub zoom: PreviewZoom,
    pub show_guides: bool,
}

impl Default for PreviewPanelState {
    fn default() -> Self {
        Self {
            current_face: 0,
            zoom: PreviewZoom::Fit,
            show_guides: true,
        }
    }
}

pub(super) fn show_preview_panel(
    ui: &mut egui::Ui,
    state: &mut PreviewPanelState,
    plan: Option<&PrintPlan>,
    texture: Option<&egui::TextureHandle>,
    loading: bool,
    error: Option<&str>,
) {
    let colors = theme::palette(if ui.visuals().dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    });
    let total_faces = plan.map_or(0, |p| p.total_faces);
    if total_faces > 0 && state.current_face >= total_faces {
        state.current_face = total_faces - 1;
    }

    // Top preview toolbar: sheet navigation, zoom, and guide toggle
    ui.horizontal(|ui| {
        let can_prev = total_faces > 0 && state.current_face > 0;
        let can_next = total_faces > 0 && state.current_face + 1 < total_faces;

        if ui
            .add_enabled(can_prev, egui::Button::new("◀").small())
            .on_hover_text("Cara anterior (←)")
            .clicked()
        {
            state.current_face = state.current_face.saturating_sub(1);
        }

        if let Some(p) = plan
            && let Some(face) = p.face_at(state.current_face)
        {
            let side_tag = if p.duplex.is_two_sided()
                || p.sheets
                    .get(face.sheet_index)
                    .and_then(|s| s.back.as_ref())
                    .is_some()
            {
                match face.side {
                    SheetFaceSide::Front => " · Anverso",
                    SheetFaceSide::Back => " · Reverso",
                }
            } else {
                ""
            };
            ui.label(
                RichText::new(format!(
                    "Hoja {} / {}{side_tag}",
                    face.sheet_index + 1,
                    p.sheets.len()
                ))
                .small()
                .strong(),
            );
        } else {
            ui.label(
                RichText::new("Sin vista previa")
                    .small()
                    .color(colors.muted),
            );
        }

        if ui
            .add_enabled(can_next, egui::Button::new("▶").small())
            .on_hover_text("Cara siguiente (→)")
            .clicked()
        {
            state.current_face += 1;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut state.show_guides, RichText::new("Márgenes").small())
                .on_hover_text("Mostrar área no imprimible y márgenes configurados");
            egui::ComboBox::from_id_salt("print-preview-zoom")
                .width(78.0)
                .selected_text(RichText::new(state.zoom.label()).small())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.zoom, PreviewZoom::Fit, "Ajustar");
                    for pct in [75.0_f32, 100.0, 125.0, 150.0] {
                        ui.selectable_value(
                            &mut state.zoom,
                            PreviewZoom::Percent(pct),
                            format!("{pct:.0} %"),
                        );
                    }
                });
        });
    });

    ui.add_space(4.0);

    // Canvas area displaying the physical sheet
    let canvas_height = (ui.available_height() - 28.0).max(180.0);
    let canvas_width = (ui.available_width() - 2.0).max(160.0);
    egui::Frame::new()
        .fill(colors.canvas)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(canvas_width - 16.0, canvas_height - 16.0));
            ui.set_max_size(Vec2::new(canvas_width - 16.0, canvas_height - 16.0));
            if let Some(err) = error {
                ui.centered_and_justified(|ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, err);
                });
                return;
            }
            let Some(p) = plan else {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Revisa el rango de páginas para generar la vista previa.")
                            .color(colors.muted),
                    );
                });
                return;
            };
            let Some(face) = p.face_at(state.current_face) else {
                return;
            };

            egui::ScrollArea::both()
                .id_salt("print-preview-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = Vec2::new(
                        (ui.available_width() - 12.0).max(140.0),
                        (canvas_height - 16.0).max(160.0),
                    );
                    let sheet_w_pt = face.paper_pt.0.max(1.0) as f32;
                    let sheet_h_pt = face.paper_pt.1.max(1.0) as f32;
                    let fit_scale = (avail.x / sheet_w_pt).min(avail.y / sheet_h_pt);
                    let scale = match state.zoom {
                        PreviewZoom::Fit => fit_scale,
                        PreviewZoom::Percent(pct) => fit_scale * (pct / 100.0),
                    };
                    let sheet_size = Vec2::new(
                        (sheet_w_pt * scale).max(60.0),
                        (sheet_h_pt * scale).max(60.0),
                    );
                    let pad_x = ((avail.x - sheet_size.x) * 0.5).max(0.0);
                    let pad_y = ((avail.y - sheet_size.y) * 0.5).max(0.0);
                    let (outer_rect, _) = ui.allocate_exact_size(
                        Vec2::new(sheet_size.x + pad_x * 2.0, sheet_size.y + pad_y * 2.0),
                        egui::Sense::hover(),
                    );
                    let sheet_rect =
                        Rect::from_min_size(outer_rect.min + Vec2::new(pad_x, pad_y), sheet_size);

                    let painter = ui.painter();
                    // Subtle crisp paper border (clean desktop styling, no exaggerated drop shadows)
                    painter.rect_filled(sheet_rect, 2, Color32::WHITE);
                    if let Some(tex) = texture {
                        painter.image(
                            tex.id(),
                            sheet_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        paint_schematic_slots(painter, sheet_rect, face, colors.muted);
                    }
                    painter.rect_stroke(
                        sheet_rect,
                        2,
                        Stroke::new(1.0, colors.border),
                        StrokeKind::Outside,
                    );

                    if state.show_guides {
                        paint_sheet_guides(painter, sheet_rect, face, colors.accent);
                    }

                    if loading {
                        let pill =
                            Rect::from_center_size(sheet_rect.center(), Vec2::new(148.0, 28.0));
                        painter.rect_filled(
                            pill,
                            6,
                            Color32::from_rgba_unmultiplied(24, 28, 34, 210),
                        );
                        painter.text(
                            pill.center(),
                            egui::Align2::CENTER_CENTER,
                            "Actualizando vista previa…",
                            egui::FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                    }
                });
        });

    // Compact sheet specification strip under the preview canvas
    if let Some(p) = plan
        && let Some(face) = p.face_at(state.current_face)
    {
        ui.add_space(3.0);
        let page_nums: Vec<String> = face
            .slots
            .iter()
            .map(|s| {
                s.source_page
                    .map_or_else(|| "Blanco".into(), |idx| format!("p.{}", idx + 1))
            })
            .collect();
        let orient = if p.landscape_sheet {
            "Horizontal"
        } else {
            "Vertical"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{:.0} × {:.0} mm · {orient} · {} DPI · [{}]",
                    p.paper_mm.0,
                    p.paper_mm.1,
                    p.effective_dpi,
                    page_nums.join(", ")
                ))
                .small()
                .color(colors.muted),
            );
        });
    }
}

fn paint_schematic_slots(
    painter: &egui::Painter,
    sheet_rect: Rect,
    face: &SheetFace,
    muted: Color32,
) {
    let sx = sheet_rect.width() / face.paper_pt.0.max(1.0) as f32;
    let sy = sheet_rect.height() / face.paper_pt.1.max(1.0) as f32;
    for slot in &face.slots {
        let r = slot.slot_rect_pt;
        let rect = Rect::from_min_size(
            sheet_rect.min + Vec2::new(r.x as f32 * sx, r.y as f32 * sy),
            Vec2::new(r.width as f32 * sx, r.height as f32 * sy),
        );
        let fill = if slot.source_page.is_some() {
            Color32::from_rgb(245, 247, 250)
        } else {
            Color32::from_rgb(252, 252, 253)
        };
        painter.rect_filled(rect, 0, fill);
        painter.rect_stroke(
            rect,
            0,
            Stroke::new(1.0, Color32::from_rgb(205, 210, 218)),
            StrokeKind::Inside,
        );
        let label = slot
            .source_page
            .map_or_else(|| "Blanco".into(), |p| format!("Pág. {}", p + 1));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(11.5),
            muted,
        );
    }
}

fn paint_sheet_guides(
    painter: &egui::Painter,
    sheet_rect: Rect,
    face: &SheetFace,
    accent: Color32,
) {
    let sx = sheet_rect.width() / face.paper_pt.0.max(1.0) as f32;
    let sy = sheet_rect.height() / face.paper_pt.1.max(1.0) as f32;

    // 1. Hardware non-printable border tint (outside printable_rect_pt)
    let pr = face.printable_rect_pt;
    let printable = Rect::from_min_size(
        sheet_rect.min + Vec2::new(pr.x as f32 * sx, pr.y as f32 * sy),
        Vec2::new(pr.width as f32 * sx, pr.height as f32 * sy),
    )
    .intersect(sheet_rect);
    let non_print_tint = Color32::from_rgba_unmultiplied(180, 68, 68, 22);
    if printable.top() > sheet_rect.top() {
        painter.rect_filled(
            Rect::from_min_max(
                sheet_rect.min,
                Pos2::new(sheet_rect.right(), printable.top()),
            ),
            0,
            non_print_tint,
        );
    }
    if printable.bottom() < sheet_rect.bottom() {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(sheet_rect.left(), printable.bottom()),
                sheet_rect.max,
            ),
            0,
            non_print_tint,
        );
    }
    if printable.left() > sheet_rect.left() {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(sheet_rect.left(), printable.top()),
                Pos2::new(printable.left(), printable.bottom()),
            ),
            0,
            non_print_tint,
        );
    }
    if printable.right() < sheet_rect.right() {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(printable.right(), printable.top()),
                Pos2::new(sheet_rect.right(), printable.bottom()),
            ),
            0,
            non_print_tint,
        );
    }

    // 2. Effective content area outline (margins + binding gutter)
    let ca = face.content_area_pt;
    let content = Rect::from_min_size(
        sheet_rect.min + Vec2::new(ca.x as f32 * sx, ca.y as f32 * sy),
        Vec2::new(ca.width as f32 * sx, ca.height as f32 * sy),
    )
    .intersect(sheet_rect);
    painter.rect_stroke(
        content,
        0,
        Stroke::new(1.0, accent.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
}
