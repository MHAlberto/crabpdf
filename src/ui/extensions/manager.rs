//! Native extension workspace. Package and process operations stay in the controller.
use super::*;

use crabpdf_extension_api::OutputKind;

pub(super) const CATEGORIES: &[(u8, &str)] = &[
    (0, "Lectura y enfoque"),
    (1, "OCR y texto"),
    (2, "Oficina PDF"),
];

struct CatalogQuickEntry {
    code: &'static str,
    id: &'static str,
    name: &'static str,
    category: u8,
    summary: &'static str,
}

const OFFICIAL_CATALOG: &[CatalogQuickEntry] = &[
    CatalogQuickEntry {
        code: "100003",
        id: "org.crabpdf.pomodoro",
        name: "Pomodoro",
        category: 0,
        summary: "Ciclos de enfoque y descanso largo con ritmos configurables.",
    },
    CatalogQuickEntry {
        code: "100005",
        id: "org.crabpdf.reading-stats",
        name: "Estadísticas de lectura",
        category: 0,
        summary: "Tiempo activo, páginas vistas, ritmo medio, ETA y meta de sesión.",
    },
    CatalogQuickEntry {
        code: "100006",
        id: "org.crabpdf.reading-guide",
        name: "Guía de lectura",
        category: 0,
        summary: "Franja, regla o máscara de enfoque oscuro con seguimiento del puntero.",
    },
    CatalogQuickEntry {
        code: "100002",
        id: "org.crabpdf.math-ocr",
        name: "OCR de ecuaciones",
        category: 1,
        summary: "Recorta fórmulas matemáticas del PDF y obtén código LaTeX local.",
    },
    CatalogQuickEntry {
        code: "100004",
        id: "org.crabpdf.text-ocr",
        name: "OCR de texto",
        category: 1,
        summary: "Extrae texto de páginas escaneadas en español o inglés con Tesseract.",
    },
    CatalogQuickEntry {
        code: "100001",
        id: "org.crabpdf.selection-info",
        name: "Información de la selección",
        category: 1,
        summary: "Inspecciona el texto y los datos de imagen de un recorte del PDF.",
    },
    CatalogQuickEntry {
        code: "100007",
        id: "org.crabpdf.pdf-organizer",
        name: "Organizar PDF",
        category: 2,
        summary: "Extrae, quita, reordena, rota, divide o combina páginas en copias.",
    },
    CatalogQuickEntry {
        code: "100008",
        id: "org.crabpdf.pdf-editor",
        name: "Editar y firmar PDF",
        category: 2,
        summary: "Añade firma visual, texto, imágenes, numeración o marcas de agua.",
    },
];

pub(in crate::ui) fn palette(ui: &egui::Ui) -> theme::Palette {
    theme::palette(if ui.visuals().dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    })
}

pub(in crate::ui) fn primary(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    let colors = palette(ui);
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(label).strong().color(colors.accent))
            .fill(colors.accent.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0, colors.accent)),
    )
}

pub(in crate::ui) fn card(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(ui);
    egui::Frame::new()
        .fill(colors.canvas)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                contents(ui);
            });
        });
}

pub(in crate::ui) fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.45)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().strong().color(color));
        });
}

pub(super) fn category_rank(manifest: &crabpdf_extension_api::Manifest) -> u8 {
    if matches!(
        manifest.panel,
        Some(HostPanel::PdfOrganizer | HostPanel::PdfEditor)
    ) {
        2
    } else if manifest.timer.is_some()
        || matches!(
            manifest.panel,
            Some(HostPanel::ReadingStatistics | HostPanel::ReadingGuide)
        )
    {
        0
    } else {
        1
    }
}

pub(super) fn category_label(manifest: &crabpdf_extension_api::Manifest) -> &'static str {
    match category_rank(manifest) {
        0 => "Lectura y enfoque",
        2 => "Oficina PDF",
        _ => "OCR y texto",
    }
}

fn muted(ui: &mut egui::Ui, label: impl Into<egui::RichText>) {
    ui.label(label.into().color(palette(ui).muted));
}

fn surface(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(ui);
    egui::Frame::new()
        .fill(colors.canvas)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(8)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                contents(ui);
            });
        });
}

fn package_header(ui: &mut egui::Ui, name: &str, detail: &str) {
    ui.label(egui::RichText::new(name).size(20.0).strong());
    muted(ui, detail);
}

fn command_data(command: &ExtensionCommand) -> &'static str {
    match (command.input, command.output) {
        (InputKind::Region, OutputKind::Latex) => "Recorte del PDF · LaTeX",
        (InputKind::Region, OutputKind::Text) => "Recorte del PDF · Texto",
        (InputKind::Text, OutputKind::Latex) => "Texto seleccionado · LaTeX",
        (InputKind::Text, OutputKind::Text) => "Texto seleccionado · Texto",
        (InputKind::None, OutputKind::Latex) => "LaTeX",
        (InputKind::None, OutputKind::Text) => "Texto",
    }
}

impl Extensions {
    pub(in crate::ui) fn show(&mut self, ctx: &egui::Context, data: &std::path::Path) {
        if !self.open {
            return;
        }
        let repository = Repository::new(data);
        let mut open = true;
        let screen = ctx.content_rect();
        let viewport = screen.size();
        let width = (viewport.x - 48.0).clamp(280.0, 780.0);
        let height = (viewport.y - 110.0).clamp(280.0, 520.0);
        egui::Window::new("Extensiones")
            .id(egui::Id::new("extensions-workspace"))
            .collapsible(false)
            .default_pos(screen.center() - egui::vec2(width * 0.5, height * 0.5))
            .default_width(width)
            .max_width((viewport.x - 24.0).max(260.0))
            .default_height(height)
            .max_height((viewport.y - 68.0).max(220.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let installed_label = format!("Instaladas ({})", self.inventory.packages.len());
                    ui.selectable_value(&mut self.show_catalog_tab, false, installed_label);
                    ui.selectable_value(&mut self.show_catalog_tab, true, "Catálogo oficial");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new("Desde carpeta…"))
                            .on_hover_text("Revisar e instalar un paquete local")
                            .clicked()
                        {
                            self.preview = None;
                            self.picker =
                                Some(crate::desktop::dialogs::PendingDialog::extension_folder());
                        }
                    });
                });
                ui.separator();
                self.show_manager_status(ui);
                egui::ScrollArea::vertical()
                    .id_salt("extension-workspace-body")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.preview.is_some() {
                            self.show_local_preview(ui, ctx, &repository);
                        } else if self.show_catalog_tab {
                            self.show_catalog(ui, ctx, &repository);
                        } else {
                            self.show_installed(ui, ctx, &repository, data);
                        }
                    });
            });
        self.open &= open;
    }

    fn show_installed(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        repository: &Repository,
        data: &std::path::Path,
    ) {
        let active = self.inventory.packages.iter().filter(|p| p.enabled).count();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Biblioteca");
            muted(
                ui,
                format!(
                    "{} paquetes · {active} activos",
                    self.inventory.packages.len()
                ),
            );
            if !self.inventory.packages.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_filter)
                        .hint_text("Filtrar por nombre o categoría…")
                        .desired_width(178.0),
                );
                if !self.search_filter.is_empty() && ui.small_button("×").clicked() {
                    self.search_filter.clear();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Buscar actualizaciones"))
                    .clicked()
                {
                    self.show_catalog_tab = true;
                    self.catalog_preview = None;
                    let installed =
                        self.inventory
                            .packages
                            .iter()
                            .map(package_key)
                            .chain(self.inventory.issues.iter().filter_map(|issue| {
                                Some((issue.id.clone(), issue.version.clone()?))
                            }))
                            .collect();
                    self.operation_label = "Buscando actualizaciones…";
                    self.manage(ctx, move || {
                        catalog::updates(installed).map(ManagementResult::Updates)
                    });
                }
            });
        });
        ui.add_space(6.0);
        if self.inventory.packages.is_empty() {
            if self.operation.is_none() {
                surface(ui, |ui| {
                    package_header(
                        ui,
                        "Añade tu primera extensión",
                        "Explora las 8 extensiones oficiales en el catálogo o instala una carpeta local.",
                    );
                    ui.add_space(6.0);
                    if primary(ui, true, "Explorar catálogo oficial").clicked() {
                        self.show_catalog_tab = true;
                    }
                });
            }
        } else {
            if self.focused.as_ref().is_none_or(|key| {
                !self
                    .inventory
                    .packages
                    .iter()
                    .any(|p| p.manifest.id == key.0 && p.manifest.version == key.1)
            }) {
                self.focused = self
                    .inventory
                    .packages
                    .iter()
                    .find(|p| p.enabled)
                    .or_else(|| self.inventory.packages.first())
                    .map(package_key);
            }
            if ui.available_width() >= 590.0 {
                let list_width = 238.0;
                let detail_width = ui.available_width() - list_width - ui.spacing().item_spacing.x;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(list_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(list_width);
                            self.package_list(ui);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(detail_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(detail_width);
                            surface(ui, |ui| {
                                self.show_package(ui, ctx, repository, data);
                            });
                        },
                    );
                });
            } else {
                self.package_list(ui);
                ui.add_space(6.0);
                surface(ui, |ui| {
                    self.show_package(ui, ctx, repository, data);
                });
            }
        }
        if self.inventory.over_limit {
            muted(
                ui,
                "El inventario alcanzó su límite. Desinstala versiones para ver las restantes.",
            );
        }
        for issue in &self.inventory.issues {
            ui.strong(&issue.id);
            muted(ui, issue.detail.as_str());
            if let Some(version) = &issue.version
                && ui
                    .add_enabled(!self.busy(), egui::Button::new("Revisar desinstalación"))
                    .clicked()
            {
                self.pending_remove = Some((issue.id.clone(), version.clone()));
            }
            if let Some(version) = &issue.version
                && self.pending_remove.as_ref() == Some(&(issue.id.clone(), version.clone()))
            {
                let key = (issue.id.clone(), version.clone());
                let id = issue.id.clone();
                self.confirm_removal(ui, ctx, repository, &key, &id);
                break;
            }
        }
    }

    fn package_list(&mut self, ui: &mut egui::Ui) {
        let query = self.search_filter.trim().to_ascii_lowercase();
        let mut shown = 0usize;
        for package in &self.inventory.packages {
            let category = category_label(&package.manifest);
            if !query.is_empty()
                && !package.manifest.name.to_ascii_lowercase().contains(&query)
                && !package.manifest.id.to_ascii_lowercase().contains(&query)
                && !category.to_ascii_lowercase().contains(&query)
            {
                continue;
            }
            shown += 1;
            let key = package_key(package);
            let status = if package.enabled {
                "● Activa"
            } else {
                "○ Inactiva"
            };
            let colors = palette(ui);
            let mut label = egui::text::LayoutJob::default();
            label.append(
                &format!("{}\n", package.manifest.name),
                0.0,
                egui::TextFormat::simple(
                    egui::FontId::proportional(13.5),
                    ui.visuals().text_color(),
                ),
            );
            label.append(
                &format!("{status} · {category} · v{}", key.1),
                0.0,
                egui::TextFormat::simple(
                    egui::FontId::proportional(11.0),
                    if package.enabled {
                        colors.accent
                    } else {
                        colors.muted
                    },
                ),
            );
            let selected = self.focused.as_ref() == Some(&key);
            if ui
                .add_sized(
                    [ui.available_width(), 50.0],
                    egui::Button::new(label).selected(selected).wrap(),
                )
                .clicked()
            {
                self.focused = Some(key);
                self.pending_remove = None;
            }
        }
        if shown == 0 {
            muted(ui, "Sin coincidencias para el filtro.");
        }
    }

    fn show_package(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        repository: &Repository,
        data: &std::path::Path,
    ) {
        let Some(key) = self.focused.clone() else {
            return;
        };
        let Some(package) = self
            .inventory
            .packages
            .iter()
            .find(|p| p.manifest.id == key.0 && p.manifest.version == key.1)
            .cloned()
        else {
            return;
        };
        let manifest = &package.manifest;
        let colors = palette(ui);
        let active_version = self
            .inventory
            .packages
            .iter()
            .find(|p| p.enabled && p.manifest.id == key.0);
        let switch_version = !package.enabled && active_version.is_some();

        ui.horizontal_wrapped(|ui| {
            pill(ui, category_label(manifest), colors.accent);
            if package.enabled {
                pill(ui, "Activa", Color32::from_rgb(64, 174, 114));
            } else {
                pill(ui, "Inactiva", colors.muted);
            }
        });
        ui.add_space(4.0);
        package_header(ui, &manifest.name, &format!("Versión {}", key.1));
        ui.add_space(2.0);
        ui.label(&manifest.description);
        if let Some(active) = active_version.filter(|_| switch_version) {
            muted(
                ui,
                format!("Versión activa actualmente · {}", active.manifest.version),
            );
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let busy = self.busy();
            if package.enabled && primary(ui, !busy, "Abrir panel").clicked() {
                self.panels.open(&package);
                self.open = false;
            }
            let action = if package.enabled {
                "Desactivar"
            } else if switch_version {
                "Activar esta versión"
            } else {
                "Activar"
            };
            let toggle = if package.enabled {
                ui.add_enabled(!busy, egui::Button::new(action))
            } else {
                primary(ui, !busy, action)
            };
            if toggle.clicked() {
                let repository = repository.clone();
                let package = package.clone();
                self.operation_label = if package.enabled {
                    "Desactivando…"
                } else {
                    "Activando…"
                };
                self.manage(ctx, move || {
                    repository.enable(&package, !package.enabled)?;
                    repository.inventory().map(ManagementResult::Packages)
                });
            }
        });

        if package.enabled {
            ui.separator();
            if let (Some((_, page, _)), Some(_)) = (self.selected, &self.capture)
                && manifest
                    .commands
                    .iter()
                    .any(|command| command.input != InputKind::None)
            {
                muted(ui, format!("Selección lista en la página {}", page + 1));
            } else {
                muted(
                    ui,
                    "Disponible en el menú Herramientas de la barra y en el menú Extensiones.",
                );
            }
            self.panels.shortcuts(ui, &key.0, data);
        } else if manifest.panel == Some(HostPanel::ReadingStatistics) {
            muted(
                ui,
                "Al activarla se registran los totales de lectura localmente en este equipo.",
            );
        }
        ui.collapsing("Detalles del paquete", |ui| {
            muted(ui, &key.0);
            muted(ui, &manifest.target);
            for command in &manifest.commands {
                ui.label(format!("{} · {}", command.title, command_data(command)));
            }
            if let Some(timer) = manifest.timer {
                ui.label(format!(
                    "{} min de enfoque · {} min de descanso",
                    timer.focus_minutes, timer.break_minutes
                ));
            }
            ui.add_space(4.0);
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Desinstalar…"))
                .clicked()
            {
                self.pending_remove = Some(key.clone());
            }
            if self.pending_remove.as_ref() == Some(&key) {
                self.confirm_removal(ui, ctx, repository, &key, &manifest.name);
            }
        });
    }

    fn confirm_removal(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        repository: &Repository,
        key: &PackageKey,
        name: &str,
    ) {
        ui.label(format!("¿Desinstalar {name} {}?", key.1));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Confirmar desinstalación"))
                .clicked()
            {
                let key = key.clone();
                let repository = repository.clone();
                self.pending_remove = None;
                self.operation_label = "Desinstalando paquete…";
                self.manage(ctx, move || {
                    repository.remove_version(&key.0, &key.1)?;
                    repository.inventory().map(ManagementResult::Packages)
                });
            }
            if ui.button("Conservar paquete").clicked() {
                self.pending_remove = None;
            }
        });
    }

    fn trigger_catalog_lookup(&mut self, ctx: &egui::Context, code: String) {
        self.code = code.clone();
        self.operation_label = "Consultando el catálogo…";
        self.catalog_preview = None;
        self.manage(ctx, move || {
            catalog::lookup(&code).map(|package| ManagementResult::Catalog(Box::new(package)))
        });
    }

    fn show_catalog(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, repository: &Repository) {
        let mut lookup_code: Option<String> = None;
        card(ui, |ui| {
            ui.strong("Instalar por código");
            muted(
                ui,
                "Introduce un código de 6 cifras o elige una extensión oficial de la lista inferior.",
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let code = ui
                    .add_enabled(
                        !self.busy(),
                        egui::TextEdit::singleline(&mut self.code)
                            .hint_text("Ej. 100003")
                            .char_limit(6)
                            .desired_width(136.0),
                    )
                    .on_hover_text("Código de 6 cifras de la extensión");
                let valid = !self.busy() && valid_code(self.code.trim());
                if primary(ui, valid, "Consultar").clicked()
                    || (valid && code.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    lookup_code = Some(self.code.trim().to_owned());
                }
                if ui
                    .link("Ver catálogo en la web")
                    .on_hover_text(catalog::CATALOG_URL)
                    .clicked()
                {
                    let _ = crate::desktop::shell::open_external_url(catalog::CATALOG_URL);
                }
            });
        });

        if !self.updates.is_empty() {
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.strong("Actualizaciones compatibles");
                ui.horizontal_wrapped(|ui| {
                    for package in &self.updates {
                        let entry = &package.entry;
                        if ui
                            .add_enabled(
                                !self.busy(),
                                egui::Button::new(format!("{} · v{}", entry.name, entry.version)),
                            )
                            .clicked()
                        {
                            self.catalog_preview = Some(Box::new(package.clone()));
                        }
                    }
                });
            });
        }

        if let Some(package) = self.catalog_preview.as_ref() {
            let entry = &package.entry;
            let key = (entry.id.clone(), entry.version.clone());
            let installed = self
                .inventory
                .packages
                .iter()
                .any(|p| p.manifest.id == key.0 && p.manifest.version == key.1);
            let size = package.asset.bytes as f64 / 1_048_576.0;
            let size_label = if size >= 1.0 {
                format!("{size:.1} MiB")
            } else {
                format!("{} KiB", package.asset.bytes.div_ceil(1024))
            };
            let mut install = false;
            let mut dismiss = false;
            let mut reveal = false;
            let can_install = !self.busy();
            let active = self
                .inventory
                .packages
                .iter()
                .find(|p| p.enabled && p.manifest.id == key.0);
            ui.add_space(8.0);
            surface(ui, |ui| {
                package_header(
                    ui,
                    &entry.name,
                    &format!("Versión {} · #{} · {size_label}", entry.version, entry.code),
                );
                ui.label(&entry.description);
                if let Some(active) = active.filter(|_| !installed) {
                    muted(
                        ui,
                        format!("Versión activa actualmente · {}", active.manifest.version),
                    );
                }
                muted(
                    ui,
                    "Un paquete nativo se ejecuta con los permisos de tu usuario. Instala paquetes de confianza.",
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if installed {
                        reveal = primary(ui, true, "Ver en instaladas").clicked();
                    } else {
                        let label = if active.is_some() {
                            "Descargar actualización"
                        } else {
                            "Descargar e instalar"
                        };
                        install = primary(ui, can_install, label).clicked();
                    }
                    dismiss = ui.button("Cerrar ficha").clicked();
                });
            });
            if reveal {
                self.focused = Some(key);
                self.show_catalog_tab = false;
            } else if install {
                let package = package.clone();
                let repository = repository.clone();
                self.operation_label = "Descargando y verificando el paquete…";
                self.manage(ctx, move || {
                    catalog::install(&repository, &package)?;
                    repository
                        .inventory()
                        .map(|inventory| ManagementResult::Installed(inventory, key))
                });
            } else if dismiss {
                self.catalog_preview = None;
            }
        }

        // Quick-discover official extension cards grouped by category
        let colors = palette(ui);
        let mut open_pkg: Option<InstalledPackage> = None;
        let mut focus_key: Option<PackageKey> = None;
        for &(rank, title) in CATEGORIES {
            ui.add_space(10.0);
            ui.label(egui::RichText::new(title).strong().color(colors.accent));
            ui.add_space(3.0);
            for entry in OFFICIAL_CATALOG.iter().filter(|e| e.category == rank) {
                let installed_pkg = self
                    .inventory
                    .packages
                    .iter()
                    .find(|p| p.manifest.id == entry.id && p.enabled)
                    .or_else(|| {
                        self.inventory
                            .packages
                            .iter()
                            .find(|p| p.manifest.id == entry.id)
                    })
                    .cloned();
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(entry.name);
                        ui.label(
                            egui::RichText::new(format!("#{}", entry.code))
                                .small()
                                .monospace()
                                .color(colors.muted),
                        );
                        if let Some(pkg) = &installed_pkg {
                            if pkg.enabled {
                                pill(ui, "Activa", Color32::from_rgb(64, 174, 114));
                            } else {
                                pill(ui, "Instalada", colors.muted);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(pkg) = &installed_pkg {
                                if pkg.enabled {
                                    if primary(ui, true, "Abrir").clicked() {
                                        open_pkg = Some(pkg.clone());
                                    }
                                } else if ui.button("Ver").clicked() {
                                    focus_key = Some(package_key(pkg));
                                }
                            } else if primary(ui, !self.busy(), "Consultar").clicked() {
                                lookup_code = Some(entry.code.to_owned());
                            }
                        });
                    });
                    muted(ui, egui::RichText::new(entry.summary).small());
                });
                ui.add_space(4.0);
            }
        }
        if let Some(pkg) = open_pkg {
            self.panels.open(&pkg);
            self.open = false;
        } else if let Some(key) = focus_key {
            self.focused = Some(key);
            self.show_catalog_tab = false;
        } else if let Some(code) = lookup_code {
            self.trigger_catalog_lookup(ctx, code);
        }
    }

    fn show_local_preview(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        repository: &Repository,
    ) {
        let Some((path, manifest)) = self.preview.as_ref() else {
            return;
        };
        let key = (manifest.id.clone(), manifest.version.clone());
        let mut install = false;
        let mut dismiss = false;
        surface(ui, |ui| {
            package_header(
                ui,
                &manifest.name,
                &format!("Paquete local · Versión {}", manifest.version),
            );
            ui.label(&manifest.description);
            ui.label(path.display().to_string());
            for command in &manifest.commands {
                ui.label(format!("{} · {}", command.title, command_data(command)));
            }
            muted(
                ui,
                "Un paquete nativo se ejecuta con los permisos de tu usuario. Instala paquetes de confianza.",
            );
            ui.horizontal_wrapped(|ui| {
                install = primary(ui, !self.busy(), "Instalar paquete").clicked();
                dismiss = ui.button("Cancelar").clicked();
            });
        });
        if install {
            let path = path.clone();
            let manifest = manifest.clone();
            let repository = repository.clone();
            self.operation_label = "Instalando paquete…";
            self.manage(ctx, move || {
                repository.install_reviewed(&path, &manifest)?;
                repository
                    .inventory()
                    .map(|inventory| ManagementResult::Installed(inventory, key))
            });
        } else if dismiss {
            self.preview = None;
        }
    }

    fn show_manager_status(&mut self, ui: &mut egui::Ui) {
        if self.operation.is_some() || self.picker.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.picker.is_some() {
                    "Elige la carpeta del paquete…"
                } else if self.operation_label.is_empty() {
                    "Cargando extensiones…"
                } else {
                    self.operation_label
                });
            });
        }
        if let Some(message) = &self.message {
            surface(ui, |ui| {
                ui.label(message);
            });
        }
    }

    fn show_commands(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        repository: &Repository,
        package: &InstalledPackage,
        can_select: bool,
    ) -> bool {
        let colors = palette(ui);
        let commands = &package.manifest.commands;
        let needs_input = commands
            .iter()
            .any(|command| command.input != InputKind::None);
        let mut arm = false;
        let mut clear_capture = false;

        if needs_input {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("1. Área o texto del PDF")
                            .small()
                            .strong(),
                    );
                    if let (Some((_, page, _)), Some(_)) = (self.selected, &self.capture) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            pill(
                                ui,
                                &format!("Pág. {}", page + 1),
                                Color32::from_rgb(64, 174, 114),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                if let (Some(texture), Some(capture)) = (&self.capture_preview, &self.capture) {
                    egui::Frame::new()
                        .fill(colors.surface)
                        .stroke(Stroke::new(1.0, colors.border))
                        .corner_radius(6)
                        .inner_margin(6)
                        .show(ui, |ui| {
                            let avail = egui::vec2(ui.available_width().max(100.0), 112.0);
                            let tex_size = texture.size_vec2();
                            let scale = (avail.x / tex_size.x).min(avail.y / tex_size.y).min(1.0);
                            ui.vertical_centered(|ui| {
                                ui.image((texture.id(), tex_size * scale));
                                let kb = (capture.png.len() as f64 / 1024.0).max(0.1);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} × {} px · {:.1} KB",
                                        capture.width, capture.height, kb
                                    ))
                                    .small()
                                    .color(colors.muted),
                                );
                            });
                        });
                    ui.add_space(4.0);
                } else if self.capture.is_none() {
                    muted(
                        ui,
                        egui::RichText::new(if can_select {
                            "Recorta una región del PDF o usa la página actual para enviarla."
                        } else {
                            "Abre un PDF que permita copiar para usar su contenido."
                        })
                        .small(),
                    );
                }

                let label = if self.capture.is_some() {
                    "Cambiar recorte…"
                } else {
                    "Seleccionar área…"
                };
                let select = can_select && !self.busy();
                ui.horizontal_wrapped(|ui| {
                    let area = if self.capture.is_none() {
                        primary(ui, select, label)
                    } else {
                        ui.add_enabled(select, egui::Button::new(label))
                    };
                    if area.clicked() {
                        arm = true;
                    }
                    if ui
                        .add_enabled(select, egui::Button::new("Página actual"))
                        .clicked()
                    {
                        self.current_page_requested = true;
                    }
                    if self.capture.is_some()
                        && ui
                            .add_enabled(!self.busy(), egui::Button::new("Limpiar"))
                            .clicked()
                    {
                        clear_capture = true;
                    }
                });
                self.show_capture_status(ui);
            });
            ui.add_space(6.0);
        }

        if arm {
            self.selecting = true;
            self.drag = None;
            self.capture = None;
            self.capture_preview = None;
            self.capture_error = None;
            self.selected = None;
            self.focus_command = false;
            return true;
        }
        if clear_capture {
            self.capture = None;
            self.capture_preview = None;
            self.capture_error = None;
            self.selected = None;
        }

        card(ui, |ui| {
            ui.label(
                egui::RichText::new(if needs_input {
                    "2. Ejecutar extensión"
                } else {
                    "Acciones"
                })
                .small()
                .strong(),
            );
            ui.add_space(4.0);
            for command in commands {
                let ready = !self.busy()
                    && match command.input {
                        InputKind::None => true,
                        InputKind::Region => self
                            .capture
                            .as_ref()
                            .is_some_and(|capture| !capture.png.is_empty()),
                        InputKind::Text => self
                            .capture
                            .as_ref()
                            .is_some_and(|capture| !capture.text.trim().is_empty()),
                    };
                let response =
                    primary(ui, ready, &command.title).on_hover_text(command_data(command));
                if ready
                    && command.input != InputKind::None
                    && std::mem::take(&mut self.focus_command)
                {
                    response.request_focus();
                }
                if response.has_focus() {
                    self.command_button = Some(response.id);
                }
                if response.clicked() {
                    self.run(ctx, repository.clone(), package.clone(), command.clone());
                }
                muted(ui, egui::RichText::new(command_data(command)).small());
            }
        });
        false
    }

    pub(super) fn dock_header(
        &self,
        ui: &mut egui::Ui,
        package: &InstalledPackage,
        id_salt: &str,
    ) -> (bool, Option<InstalledPackage>, bool) {
        let colors = palette(ui);
        let manifest = &package.manifest;
        let mut close = false;
        let mut switch = None;
        let mut open_manager = false;
        ui.horizontal(|ui| {
            let controls_width = 76.0;
            let width = (ui.available_width() - controls_width - ui.spacing().item_spacing.x * 2.0)
                .max(76.0);
            egui::ComboBox::from_id_salt(id_salt)
                .width(width)
                .selected_text(egui::RichText::new(&manifest.name).strong())
                .show_ui(ui, |ui| {
                    for &(rank, title) in CATEGORIES {
                        let items: Vec<_> = self
                            .inventory
                            .packages
                            .iter()
                            .filter(|p| p.enabled && category_rank(&p.manifest) == rank)
                            .collect();
                        if items.is_empty() {
                            continue;
                        }
                        ui.label(
                            egui::RichText::new(title)
                                .small()
                                .strong()
                                .color(colors.muted),
                        );
                        for other in items {
                            if ui
                                .selectable_label(
                                    other.manifest.id == manifest.id,
                                    &other.manifest.name,
                                )
                                .clicked()
                            {
                                switch = Some(other.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                    }
                    if ui.button("Gestor de extensiones…").clicked() {
                        open_manager = true;
                        ui.close();
                    }
                });
            if ui
                .add_sized([46.0, 24.0], egui::Button::new("Gestor").frame(false))
                .on_hover_text("Abrir el gestor de extensiones")
                .clicked()
            {
                open_manager = true;
            }
            if ui
                .add_sized([22.0, 24.0], egui::Button::new("×").frame(false))
                .on_hover_text("Cerrar el panel de extensión")
                .clicked()
            {
                close = true;
            }
        });
        ui.horizontal(|ui| {
            pill(ui, category_label(manifest), colors.accent);
            muted(
                ui,
                egui::RichText::new(format!("v{}", manifest.version)).small(),
            );
        });
        (close, switch, open_manager)
    }

    pub(in crate::ui) fn dock(
        &mut self,
        parent: &mut egui::Ui,
        data: &std::path::Path,
        can_select: bool,
        history: crabpdf_application::profile::ReadingTotals,
    ) -> bool {
        self.command_button = None;
        if self.selecting || self.open {
            return false;
        }
        let Some(package) = self
            .inventory
            .packages
            .iter()
            .find(|package| {
                package.enabled && self.panels.active.as_ref() == Some(&package.manifest.id)
            })
            .cloned()
        else {
            return false;
        };
        let manifest = &package.manifest;
        let colors = palette(parent);
        let maximum = (parent.available_width() * 0.49).clamp(160.0, 440.0);
        let mut arm = false;
        let mut close = false;
        let mut switch = None;
        let mut open_manager = false;
        egui::Panel::right("extension-dock")
            .default_size(304.0_f32.min(maximum))
            .size_range(160.0..=maximum)
            .resizable(true)
            .frame(egui::Frame::NONE.fill(colors.surface).inner_margin(12))
            .show(parent, |ui| {
                (close, switch, open_manager) =
                    self.dock_header(ui, &package, "extension-dock-tool");
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("extension-tool", &manifest.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if manifest.timer.is_some() {
                            self.panels.timer(ui, &manifest.id);
                        } else if manifest.panel == Some(HostPanel::ReadingStatistics) {
                            self.statistics.show(ui, history);
                        } else if manifest.panel == Some(HostPanel::ReadingGuide) {
                            self.guide.show(ui);
                        } else {
                            let repository = Repository::new(data);
                            let ctx = ui.ctx().clone();
                            arm = self.show_commands(ui, &ctx, &repository, &package, can_select);
                            self.show_run_status(ui, &ctx, &package_key(&package));
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        self.panels.shortcuts(ui, &manifest.id, data);
                    });
            });
        if open_manager {
            self.open = true;
        } else if close {
            self.panels.close();
        } else if let Some(package) = switch {
            self.panels.open(&package);
        }
        arm
    }
}
