//! Built-in PDF region snapshot tool (crop with dimmed overlay, clipboard copy, and PNG export).
use super::{ReaderApp, theme};
use crate::desktop::dialogs::PendingDialog;
use crabpdf_core::document::{Bounds, DocumentId, ReaderError, SelectionCapture};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, StrokeKind};
use std::io::Write;
use std::sync::mpsc;

const SNAPSHOT_TOKEN_BIT: u64 = 1 << 63;

struct CapturedSnapshot {
    page: usize,
    width: u32,
    height: u32,
    png: Vec<u8>,
    rgba: Vec<u8>,
    texture: egui::TextureHandle,
}

#[derive(Default)]
pub(super) struct SnapshotTool {
    pub(super) active: bool,
    drag: Option<(DocumentId, usize, Pos2)>,
    serial: u64,
    pending: Option<(u64, DocumentId, usize)>,
    captured: Option<CapturedSnapshot>,
    save_dialog: Option<PendingDialog>,
    copy_job: Option<mpsc::Receiver<Result<(), String>>>,
    status: Option<String>,
    error: Option<String>,
}

impl SnapshotTool {
    pub(super) fn start(&mut self) {
        self.active = true;
        self.drag = None;
        self.pending = None;
        self.captured = None;
        self.save_dialog = None;
        self.status = None;
        self.error = None;
    }

    pub(super) fn cancel(&mut self) -> bool {
        let was_open = self.active
            || self.drag.is_some()
            || self.pending.is_some()
            || self.captured.is_some()
            || self.error.is_some();
        self.active = false;
        self.drag = None;
        self.pending = None;
        self.captured = None;
        self.save_dialog = None;
        self.status = None;
        self.error = None;
        was_open
    }

    pub(super) fn is_modal_open(&self) -> bool {
        self.captured.is_some() || self.pending.is_some() || self.error.is_some()
    }

    pub(super) fn owns_token(&self, token: u64) -> bool {
        token & SNAPSHOT_TOKEN_BIT != 0
    }

    fn next_token(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1) & !SNAPSHOT_TOKEN_BIT;
        SNAPSHOT_TOKEN_BIT | self.serial
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = &self.copy_job {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.status = Some("Imagen copiada al portapapeles.".into());
                    self.error = None;
                    self.copy_job = None;
                }
                Ok(Err(message)) => {
                    self.error = Some(message);
                    self.copy_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("No se pudo copiar la imagen al portapapeles.".into());
                    self.copy_job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((_, paths)) = self
            .save_dialog
            .as_mut()
            .and_then(|dialog| dialog.poll(ctx))
        {
            self.save_dialog = None;
            if let Some(mut path) = paths.into_iter().next()
                && let Some(captured) = &self.captured
            {
                if path.extension().is_none() {
                    path.set_extension("png");
                }
                match crabpdf_runtime::storage::fileops::atomic_write(&path, |file| {
                    file.write_all(&captured.png)
                }) {
                    Ok(()) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        self.status = Some(format!("Captura guardada · {name}"));
                        self.error = None;
                    }
                    Err(error) => {
                        self.error = Some(format!("No se pudo guardar la captura: {error}"));
                    }
                }
            }
        }
    }

    fn copy_to_clipboard(&mut self, ctx: &egui::Context) {
        let Some(captured) = &self.captured else {
            return;
        };
        if self.copy_job.is_some() {
            return;
        }
        let width = captured.width as usize;
        let height = captured.height as usize;
        let rgba = captured.rgba.clone();
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        match std::thread::Builder::new()
            .name("crabpdf-clipboard-image".into())
            .spawn(move || {
                let result = arboard::Clipboard::new()
                    .and_then(|mut clipboard| {
                        clipboard.set_image(arboard::ImageData {
                            width,
                            height,
                            bytes: std::borrow::Cow::Owned(rgba),
                        })
                    })
                    .map_err(|error| format!("No se pudo copiar la imagen: {error}"));
                let _ = send.send(result);
                repaint.request_repaint();
            }) {
            Ok(_) => {
                self.copy_job = Some(receive);
                self.status = Some("Copiando imagen…".into());
                self.error = None;
            }
            Err(error) => {
                self.error = Some(format!("No se pudo iniciar la copia: {error}"));
            }
        }
    }
}

/// Paints a dimmed-outside, clear-inside crop overlay with a crisp border,
/// corner handles, and live dimensions badge. Shared by Snapshot and Extensions.
pub(super) fn paint_crop_overlay(ui: &egui::Ui, page_rect: Rect, selection: Option<Rect>) {
    let painter = ui.painter();
    let Some(sel) = selection else {
        painter.rect_filled(page_rect, 0, Color32::from_black_alpha(72));
        return;
    };
    let sel = sel.intersect(page_rect);
    let scrim = Color32::from_black_alpha(150);
    // Top strip
    if sel.top() > page_rect.top() {
        painter.rect_filled(
            Rect::from_min_max(page_rect.min, egui::pos2(page_rect.right(), sel.top())),
            0,
            scrim,
        );
    }
    // Bottom strip
    if sel.bottom() < page_rect.bottom() {
        painter.rect_filled(
            Rect::from_min_max(egui::pos2(page_rect.left(), sel.bottom()), page_rect.max),
            0,
            scrim,
        );
    }
    // Left strip
    if sel.left() > page_rect.left() {
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(page_rect.left(), sel.top()),
                egui::pos2(sel.left(), sel.bottom()),
            ),
            0,
            scrim,
        );
    }
    // Right strip
    if sel.right() < page_rect.right() {
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(sel.right(), sel.top()),
                egui::pos2(page_rect.right(), sel.bottom()),
            ),
            0,
            scrim,
        );
    }

    // Crisp contrast outer shadow + vibrant inner crop frame.
    let accent = Color32::from_rgb(82, 160, 255);
    painter.rect_stroke(
        sel.expand(1.0),
        0,
        Stroke::new(1.0, Color32::from_black_alpha(190)),
        StrokeKind::Outside,
    );
    painter.rect_stroke(sel, 0, Stroke::new(2.0, accent), StrokeKind::Inside);

    // Corner L-bracket handles for unmistakable crop margins.
    let arm = 12.0_f32.min(sel.width() * 0.35).min(sel.height() * 0.35);
    if arm >= 4.0 {
        let handle = Stroke::new(3.0, Color32::WHITE);
        let corners = [
            (sel.left_top(), egui::vec2(arm, 0.0), egui::vec2(0.0, arm)),
            (sel.right_top(), egui::vec2(-arm, 0.0), egui::vec2(0.0, arm)),
            (
                sel.left_bottom(),
                egui::vec2(arm, 0.0),
                egui::vec2(0.0, -arm),
            ),
            (
                sel.right_bottom(),
                egui::vec2(-arm, 0.0),
                egui::vec2(0.0, -arm),
            ),
        ];
        for (corner, dx, dy) in corners {
            painter.line_segment([corner, corner + dx], handle);
            painter.line_segment([corner, corner + dy], handle);
        }
    }

    // Live dimensions pill anchored neatly below (or above) the selection.
    if sel.width() >= 12.0 && sel.height() >= 12.0 {
        let label = format!("{:.0} × {:.0} pt", sel.width(), sel.height());
        let font = egui::FontId::monospace(11.5);
        let galley = painter.layout_no_wrap(label, font, Color32::WHITE);
        let pad = egui::vec2(8.0, 4.0);
        let pill_size = galley.size() + pad * 2.0;
        let below_y = sel.bottom() + 6.0;
        let y = if below_y + pill_size.y <= page_rect.bottom() - 4.0 {
            below_y
        } else {
            (sel.top() - pill_size.y - 6.0).max(page_rect.top() + 4.0)
        };
        let x = sel
            .left()
            .min(page_rect.right() - pill_size.x - 4.0)
            .max(page_rect.left() + 4.0);
        let pill = Rect::from_min_size(egui::pos2(x, y), pill_size);
        painter.rect_filled(pill, 5, Color32::from_rgba_unmultiplied(18, 22, 28, 225));
        painter.rect_stroke(
            pill,
            5,
            Stroke::new(1.0, accent.linear_multiply(0.8)),
            StrokeKind::Inside,
        );
        painter.galley(pill.min + pad, galley, Color32::WHITE);
    }
}

pub(super) fn normalized_crop_bounds(rect: Rect, sel: Rect, rotation: u8) -> Bounds {
    let normalize = |p: Pos2| {
        let x = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let y = ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        match rotation % 4 {
            1 => (y, 1.0 - x),
            2 => (1.0 - x, 1.0 - y),
            3 => (1.0 - y, x),
            _ => (x, y),
        }
    };
    let (a, b) = (normalize(sel.min), normalize(sel.max));
    Bounds {
        left: a.0.min(b.0),
        top: a.1.min(b.1),
        right: a.0.max(b.0),
        bottom: a.1.max(b.1),
    }
}

pub(super) fn decode_png_rgba(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let decoded = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|error| format!("No se pudo decodificar la captura PNG: {error}"))?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    Ok((width, height, decoded.into_raw()))
}

impl ReaderApp {
    pub(super) fn toggle_snapshot_mode(&mut self) {
        if self.snapshot.active {
            self.snapshot.cancel();
            self.notice = None;
            return;
        }
        self.extensions.cancel_selection();
        self.snapshot.start();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.view.selection_drag = None;
        }
    }

    pub(super) fn snapshot_page_interaction(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        page: usize,
        rotation: u8,
    ) -> bool {
        if !self.snapshot.active {
            return false;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let id = self.tabs[self.active].reader.id;
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
        {
            self.snapshot.drag = Some((id, page, start));
        }
        if let Some((document, anchor_page, start)) = self.snapshot.drag
            && document == id
            && anchor_page == page
            && let Some(end) = ui.input(|i| i.pointer.interact_pos())
        {
            let sel = Rect::from_two_pos(rect.clamp(start), rect.clamp(end));
            paint_crop_overlay(ui, rect, Some(sel));
            if ui.input(|i| i.pointer.primary_released()) {
                self.snapshot.drag = None;
                if sel.width() >= 4.0 && sel.height() >= 4.0 {
                    let bounds = normalized_crop_bounds(rect, sel, rotation);
                    self.capture_snapshot(page, bounds, ui.ctx());
                }
            }
        } else {
            paint_crop_overlay(ui, rect, None);
            if self.snapshot.drag.is_some() && ui.input(|i| i.pointer.primary_released()) {
                self.snapshot.drag = None;
            }
        }
        true
    }

    fn capture_snapshot(&mut self, page: usize, bounds: Bounds, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if !tab
            .reader
            .state
            .details
            .as_ref()
            .is_some_and(|details| details.can_copy)
        {
            self.snapshot.active = false;
            self.notice = Some("Este documento no permite copiar capturas.".into());
            return;
        }
        let token = self.snapshot.next_token();
        let doc_id = tab.reader.id;
        let revision = tab.reader.state.content_revision;
        let rotation = tab.reader.state.rotation;
        self.snapshot.active = false;
        self.snapshot.drag = None;
        self.snapshot.captured = None;
        self.snapshot.status = None;
        self.snapshot.error = None;
        if let Some(worker) = &self.worker {
            match worker.capture(doc_id, token, revision, page, bounds, rotation) {
                Ok(()) => self.snapshot.pending = Some((token, doc_id, page)),
                Err(error) => self.snapshot.error = Some(error.to_string()),
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn accept_snapshot_capture(
        &mut self,
        ctx: &egui::Context,
        id: DocumentId,
        token: u64,
        result: Result<SelectionCapture, ReaderError>,
    ) {
        let Some((expected, expected_id, page)) = self.snapshot.pending else {
            return;
        };
        if expected != token || expected_id != id {
            return;
        }
        self.snapshot.pending = None;
        match result {
            Ok(capture) => match decode_png_rgba(&capture.png) {
                Ok((width, height, rgba)) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [width as usize, height as usize],
                        &rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("snapshot-preview-{token}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.snapshot.captured = Some(CapturedSnapshot {
                        page,
                        width,
                        height,
                        png: capture.png,
                        rgba,
                        texture,
                    });
                }
                Err(error) => self.snapshot.error = Some(error),
            },
            Err(error) => self.snapshot.error = Some(error.to_string()),
        }
    }

    pub(super) fn show_snapshot_ui(&mut self, ctx: &egui::Context) {
        if self.snapshot.active {
            let palette = theme::palette(self.preferences.theme);
            let mut cancel = false;
            egui::Area::new(egui::Id::new("snapshot-crop-banner"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 52.0))
                .movable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0, palette.accent))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong("Modo recorte");
                                ui.label(
                                    RichText::new(
                                        "Arrastra un rectángulo sobre el PDF · Esc cancela",
                                    )
                                    .color(palette.muted),
                                );
                                if ui.button("Cancelar").clicked() {
                                    cancel = true;
                                }
                            });
                        });
                });
            if cancel {
                self.snapshot.cancel();
            }
            return;
        }
        if !self.snapshot.is_modal_open() {
            return;
        }
        let palette = theme::palette(self.preferences.theme);
        let mut open = true;
        let mut rearm = false;
        let mut trigger_copy = false;
        let mut trigger_save = false;
        let screen = ctx.content_rect();
        let max_w = (screen.width() - 64.0).clamp(320.0, 620.0);
        let max_h = (screen.height() - 120.0).clamp(240.0, 540.0);
        egui::Window::new("Captura del documento")
            .id(egui::Id::new("native-snapshot-preview"))
            .collapsible(false)
            .resizable(true)
            .default_width(max_w.min(480.0))
            .max_width(max_w)
            .max_height(max_h)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                if self.snapshot.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Generando captura en alta resolución…");
                    });
                    return;
                }
                if let Some(error) = &self.snapshot.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if let Some(status) = &self.snapshot.status {
                    ui.label(RichText::new(status).color(palette.accent).strong());
                }
                if let Some(captured) = &self.snapshot.captured {
                    let kb = (captured.png.len() as f64 / 1024.0).max(0.1);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Página {} · {} × {} px · {:.1} KB",
                                captured.page + 1,
                                captured.width,
                                captured.height,
                                kb
                            ))
                            .small()
                            .color(palette.muted),
                        );
                    });
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(palette.canvas)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(6)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            let avail = egui::vec2(
                                ui.available_width().max(160.0),
                                (max_h - 170.0).clamp(120.0, 320.0),
                            );
                            let tex_size = captured.texture.size_vec2();
                            let scale = (avail.x / tex_size.x).min(avail.y / tex_size.y).min(1.0);
                            let draw_size = tex_size * scale;
                            ui.vertical_centered(|ui| {
                                ui.image((captured.texture.id(), draw_size));
                            });
                        });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let copy_btn = ui.add_enabled(
                            self.snapshot.copy_job.is_none(),
                            egui::Button::new(
                                RichText::new("Copiar imagen")
                                    .strong()
                                    .color(palette.accent),
                            )
                            .fill(palette.accent.gamma_multiply(0.12))
                            .stroke(Stroke::new(1.0, palette.accent)),
                        );
                        if copy_btn.clicked() {
                            trigger_copy = true;
                        }
                        if ui
                            .add_enabled(
                                self.snapshot.save_dialog.is_none(),
                                egui::Button::new("Guardar PNG…"),
                            )
                            .clicked()
                        {
                            trigger_save = true;
                        }
                        if ui.button("Nuevo recorte").clicked() {
                            rearm = true;
                        }
                    });
                }
            });
        if !open {
            self.snapshot.cancel();
            return;
        }
        if rearm {
            self.snapshot.start();
            return;
        }
        if trigger_copy {
            self.snapshot.copy_to_clipboard(ctx);
        }
        if trigger_save
            && let Some(captured) = &self.snapshot.captured
            && let Some(tab) = self.tabs.get(self.active)
        {
            let stem = tab
                .reader
                .path
                .file_stem()
                .map_or_else(|| "captura".into(), |s| s.to_string_lossy().into_owned());
            let filename = format!("{stem}-p{}.png", captured.page + 1);
            self.snapshot.save_dialog = Some(PendingDialog::snapshot_png(tab.reader.id, filename));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_tokens_are_isolated_from_extension_tokens() {
        let mut tool = SnapshotTool::default();
        let t1 = tool.next_token();
        let t2 = tool.next_token();
        assert!(tool.owns_token(t1));
        assert!(tool.owns_token(t2));
        assert_ne!(t1, t2);
        assert!(!tool.owns_token(1));
        assert!(!tool.owns_token(42));
    }

    #[test]
    fn normalized_crop_bounds_stay_within_unit_square_across_rotations() {
        let page = Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(400.0, 600.0));
        let sel = Rect::from_min_size(egui::pos2(180.0, 170.0), egui::vec2(120.0, 180.0));
        for rotation in 0..4_u8 {
            let b = normalized_crop_bounds(page, sel, rotation);
            assert!((0.0..=1.0).contains(&b.left));
            assert!((0.0..=1.0).contains(&b.right));
            assert!((0.0..=1.0).contains(&b.top));
            assert!((0.0..=1.0).contains(&b.bottom));
            assert!(b.right > b.left);
            assert!(b.bottom > b.top);
        }
    }
}
