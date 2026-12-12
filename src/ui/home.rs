use super::{Action, ReaderApp, icons, theme};
use eframe::egui::{self, Color32, Rect, RichText, Sense};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

const HOME_GRID_GAP: f32 = 16.0;
const HOME_CARD_MIN_WIDTH: f32 = 194.0;

fn home_grid_layout(available_width: f32) -> (usize, f32) {
    let available = available_width.max(HOME_CARD_MIN_WIDTH);
    let columns = ((available + HOME_GRID_GAP) / (HOME_CARD_MIN_WIDTH + HOME_GRID_GAP))
        .floor()
        .max(1.0) as usize;
    let card_width = ((available - HOME_GRID_GAP * (columns - 1) as f32) / columns as f32)
        .floor()
        .max(HOME_CARD_MIN_WIDTH);
    (columns, card_width)
}

impl ReaderApp {
    pub(super) fn library_home(&mut self, ui: &mut egui::Ui) {
        let palette = theme::palette(self.preferences.theme);
        let mut open = None;
        let mut forget = None;
        egui::Frame::NONE.inner_margin(16).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("library-home").show(ui, |ui| {
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.heading("Tu biblioteca");
                ui.add_space(14.0);
                if ui.button("Abrir documento…").clicked() { self.execute(Action::Open, ui.ctx()); }
                if ui.button("Colecciones").clicked() { self.execute(Action::Collections, ui.ctx()); }
                self.extensions.statistics_button(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.selectable_label(self.library_frequent, "Frecuentes").clicked() { self.library_frequent = true; }
                    if ui.selectable_label(!self.library_frequent, "Recientes").clicked() { self.library_frequent = false; }
                });
            });
            ui.label(RichText::new("Continúa donde dejaste la lectura. Inicio conserva tus documentos abiertos.").color(palette.muted));
            ui.add_space(20.0);
            let order: Vec<(usize, Option<String>)> = {
                let library_index: HashMap<&Path, (u64, &str)> = self
                    .preferences
                    .library
                    .iter()
                    .map(|entry| (entry.path.as_path(), (entry.opens, entry.title.as_str())))
                    .collect();
                let mut indices: Vec<usize> = (0..self.preferences.recent.len()).collect();
                if self.library_frequent {
                    indices.sort_by_key(|&index| {
                        let path = self.preferences.recent[index].path.as_path();
                        std::cmp::Reverse(library_index.get(path).map_or(0, |&(opens, _)| opens))
                    });
                }
                indices
                    .into_iter()
                    .map(|index| {
                        let path = self.preferences.recent[index].path.as_path();
                        let title = library_index
                            .get(path)
                            .map(|&(_, title)| title)
                            .filter(|title| !title.is_empty())
                            .map(str::to_owned);
                        (index, title)
                    })
                    .collect()
            };
            if order.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Un espacio para leer.");
                    ui.label("Abre un PDF, libro, cómic o imagen, o arrástralo a esta ventana.");
                    ui.label(RichText::new("Ctrl / ⌘ + O").color(palette.muted));
                });
            }
            let (columns, card_width) = home_grid_layout(ui.available_width());
            for row in order.chunks(columns) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = HOME_GRID_GAP;
                    for (index, title_owned) in row {
                        let index = *index;
                        let path = self.preferences.recent[index].path.clone();
                        let saved_page = self.preferences.recent[index].page;
                        egui::Frame::new().fill(palette.surface).corner_radius(5).inner_margin(8).show(ui, |ui| {
                            ui.vertical(|ui| {
                            let inner_width = (card_width - 16.0).max(120.0);
                            ui.set_width(inner_width);
                            let (rect, response) = ui.allocate_exact_size(egui::vec2(inner_width, 160.0), Sense::click());
                            let visible = ui.is_rect_visible(rect);
                            let texture = if visible { self.need_cover(&path) } else { None };
                            if let Some(texture) = texture {
                                let image_size = texture.size_vec2();
                                let scale = (rect.width() / image_size.x).min(rect.height() / image_size.y);
                                let target = Rect::from_center_size(rect.center(), image_size * scale);
                                ui.painter().image(texture.id(), target, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0,1.0)), Color32::WHITE);
                            } else {
                                icons::paint(ui, icons::Icon::Document, Rect::from_center_size(rect.center(), egui::vec2(38.0,48.0)), palette.muted);
                            }
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            let title = title_owned.as_deref().unwrap_or(&name);
                            let label = ui.add(egui::Label::new(title).truncate().sense(Sense::click()));
                            ui.add(egui::Label::new(RichText::new(name.as_ref()).small().color(palette.muted)).truncate());
                            if let Some(error) = self.cover_errors.get(&path) {
                                ui.label(RichText::new("Portada no disponible").small().color(palette.muted)).on_hover_text(error);
                            } else {
                                ui.label(RichText::new(format!("Continuar en página {}", saved_page + 1)).small().color(palette.muted));
                            }
                            let response = response.union(label).on_hover_text(path.display().to_string());
                            if response.clicked() { open = Some(self.preferences.recent[index].clone()); }
                            response.context_menu(|ui| {
                                if ui.button("Abrir documento").clicked() { open = Some(self.preferences.recent[index].clone()); ui.close(); }
                                if ui.button("Quitar del historial").on_hover_text("Conserva el archivo PDF en su carpeta.").clicked() { forget = Some(path.clone()); ui.close(); }
                                if self.cover_errors.contains_key(&path) && ui.button("Volver a intentar portada").clicked() { self.cover_errors.remove(&path); ui.close(); }
                            });
                            });
                        });
                    }
                });
                ui.add_space(HOME_GRID_GAP);
            }
        });
        });
        if let Some(saved) = open {
            self.open_document(saved.path.clone(), Some(saved));
        }
        if let Some(path) = forget {
            self.forget_recent(&path);
        }
    }

    fn need_cover(&mut self, path: &Path) -> Option<Arc<egui::TextureHandle>> {
        let path = path.to_owned();
        if let Some(texture) = self.covers.get(&path) {
            return Some(texture);
        }
        if self.cover_errors.contains_key(&path) {
            return None;
        }
        if self.pending_covers.insert(path.clone())
            && let Some(worker) = &self.worker
        {
            let cache = Some(self.app_paths.data.join("covers"));
            if let Err(error) = worker.cover(path.clone(), cache) {
                self.pending_covers.remove(&path);
                self.cover_errors.insert(path, error.to_string());
            }
        }
        None
    }

    pub fn home_active(&self) -> bool {
        self.home
    }
    pub fn library_cover_ready(&self, path: &Path) -> bool {
        self.covers
            .contains(&path.canonicalize().unwrap_or_else(|_| path.to_owned()))
    }
    pub fn forget_recent(&mut self, path: &Path) {
        let normalized = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let path = normalized.as_path();
        self.preferences.forget(path);
        self.covers.retain(|saved| saved != path);
        self.cover_errors.remove(path);
        self.save_preferences();
    }
    pub fn recent_count(&self) -> usize {
        self.preferences.recent.len()
    }
}

#[cfg(test)]
mod home_grid_tests {
    use super::*;

    #[test]
    fn library_grid_scales_beyond_six_columns_and_fills_wide_viewports() {
        for width in [400.0_f32, 1048.0, 1468.0, 1888.0, 2528.0] {
            let (columns, card_width) = home_grid_layout(width);
            let row_width = columns as f32 * card_width + (columns - 1) as f32 * HOME_GRID_GAP;
            assert!(
                row_width <= width + 0.01,
                "row overflowed {width}: columns={columns}, card_width={card_width}, row_width={row_width}"
            );
            assert!(
                width - row_width < columns as f32 + 1.0,
                "row left unused space on {width}: columns={columns}, card_width={card_width}, row_width={row_width}"
            );
        }
        assert!(home_grid_layout(1888.0).0 > 6);
    }
}
