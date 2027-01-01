//! Right panel of the print dialog: capability-driven settings controls.
use super::super::theme;
use crate::config::Theme;
use crabpdf_application::printing::{
    BackendPolicy, BookletBinding, BookletSubset, CapabilitySupport, ColorMode, DuplexMode,
    GutterEdge, ImpositionMode, MarginsPreset, NupLayout, NupOrder, Orientation, PageSelection,
    PageSubset, PrintPlan, PrintSettings, PrinterCapabilities, ScaleMode,
};
use crabpdf_core::document::Bounds;
use eframe::egui::{self, RichText};

pub(super) struct SettingsPanelActions {
    pub changed: bool,
    pub refresh_printers: bool,
    pub printer_switched: bool,
    pub save_profile: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_settings_panel(
    ui: &mut egui::Ui,
    settings: &mut PrintSettings,
    printers: &[PrinterCapabilities],
    active_caps: &PrinterCapabilities,
    plan: Option<&PrintPlan>,
    plan_error: Option<&str>,
    discovering: bool,
    querying_caps: bool,
    discovery_error: Option<&str>,
    current_page_one_based: usize,
    total_pages: usize,
    selection_region: Option<(usize, Bounds)>,
    has_saved_profile: bool,
) -> SettingsPanelActions {
    let colors = theme::palette(if ui.visuals().dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    });
    let mut actions = SettingsPanelActions {
        changed: false,
        refresh_printers: false,
        printer_switched: false,
        save_profile: false,
    };

    // 1. Impresora / Destino
    section_label(ui, "Impresora");
    ui.horizontal(|ui| {
        let selected_label = if settings.printer_name.is_empty() {
            printers
                .iter()
                .find(|p| p.is_default)
                .map_or("Predeterminada del sistema", |p| p.display_name.as_str())
        } else {
            printers
                .iter()
                .find(|p| p.printer_name == settings.printer_name)
                .map_or(settings.printer_name.as_str(), |p| p.display_name.as_str())
        };
        let combo_w = (ui.available_width() - 78.0).max(120.0);
        egui::ComboBox::from_id_salt("print-printer-select")
            .width(combo_w)
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for p in printers {
                    let tag = if p.is_virtual_pdf {
                        format!("{} (archivo)", p.display_name)
                    } else if p.is_default {
                        format!("{} (predeterminada)", p.display_name)
                    } else {
                        p.display_name.clone()
                    };
                    if ui
                        .selectable_value(&mut settings.printer_name, p.printer_name.clone(), tag)
                        .changed()
                    {
                        actions.printer_switched = true;
                        actions.changed = true;
                    }
                }
            });
        if ui
            .add_enabled(!discovering, egui::Button::new("Actualizar").small())
            .on_hover_text("Volver a consultar las impresoras y capacidades del sistema")
            .clicked()
        {
            actions.refresh_printers = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(active_caps.status.label()).small().color(
            match active_caps.status {
                crabpdf_application::printing::PrinterStatus::Ready => colors.accent,
                crabpdf_application::printing::PrinterStatus::Offline
                | crabpdf_application::printing::PrinterStatus::Error => ui.visuals().warn_fg_color,
                _ => colors.muted,
            },
        ));
        if querying_caps {
            ui.spinner();
            ui.label(
                RichText::new("Consultando capacidades…")
                    .small()
                    .color(colors.muted),
            );
        } else if !active_caps.is_virtual_pdf && !settings.printer_name.is_empty() {
            let label = if has_saved_profile {
                "Actualizar perfil"
            } else {
                "Guardar perfil"
            };
            if ui
                .small_button(label)
                .on_hover_text(
                    "Recordar papel, escala, color, dúplex y calidad para esta impresora",
                )
                .clicked()
            {
                actions.save_profile = true;
            }
        }
    });
    if let Some(err) = discovery_error {
        ui.colored_label(ui.visuals().warn_fg_color, RichText::new(err).small());
    }

    ui.separator();

    // 2. Páginas
    section_label(ui, "Páginas");
    let mut sel_kind = match &settings.selection {
        PageSelection::All => 0u8,
        PageSelection::Current => 1,
        PageSelection::Custom(_) => 2,
        PageSelection::SelectedRegion { .. } => 3,
    };
    let prev_kind = sel_kind;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut sel_kind, 0, format!("Todas ({total_pages})"));
        ui.selectable_value(
            &mut sel_kind,
            1,
            format!("Actual ({current_page_one_based})"),
        );
        ui.selectable_value(&mut sel_kind, 2, "Personalizado");
        if selection_region.is_some() {
            ui.selectable_value(&mut sel_kind, 3, "Región");
        }
    });
    if sel_kind != prev_kind {
        settings.selection = match sel_kind {
            0 => PageSelection::All,
            1 => PageSelection::Current,
            2 => PageSelection::Custom(String::new()),
            3 => selection_region
                .map(|(page, bounds)| PageSelection::SelectedRegion { page, bounds })
                .unwrap_or(PageSelection::Current),
            _ => PageSelection::All,
        };
        actions.changed = true;
    }
    if let PageSelection::Custom(ref mut raw) = settings.selection
        && ui
            .add(
                egui::TextEdit::singleline(raw)
                    .hint_text("Ej.: 1-3, 5, 8-12")
                    .desired_width(ui.available_width())
                    .char_limit(1024),
            )
            .changed()
    {
        actions.changed = true;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Filtro:").small().color(colors.muted));
        actions.changed |= ui
            .selectable_value(&mut settings.subset, PageSubset::All, "Todas")
            .changed();
        actions.changed |= ui
            .selectable_value(&mut settings.subset, PageSubset::Odd, "Impares")
            .changed();
        actions.changed |= ui
            .selectable_value(&mut settings.subset, PageSubset::Even, "Pares")
            .changed();
        actions.changed |= ui
            .checkbox(&mut settings.reverse_order, "Orden inverso")
            .changed();
    });
    if let Some(err) = plan_error {
        ui.colored_label(ui.visuals().warn_fg_color, RichText::new(err).small());
    }

    ui.separator();

    // 3. Copias & Color
    let max_copies = active_caps.effective_max_copies();
    if !active_caps.is_virtual_pdf {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Copias").strong());
            let mut copies = settings.copies.clamp(1, max_copies);
            if ui
                .add(egui::DragValue::new(&mut copies).range(1..=max_copies))
                .changed()
            {
                settings.copies = copies;
                actions.changed = true;
            }
            if settings.copies > 1 {
                let collate_enabled = !active_caps.collate.is_known_unsupported();
                ui.add_enabled_ui(collate_enabled, |ui| {
                    actions.changed |= ui.checkbox(&mut settings.collate, "Intercalar").changed();
                });
            }
        });
        ui.add_space(4.0);
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("Color").strong());
        let color_ok = !active_caps.color.is_known_unsupported();
        ui.add_enabled_ui(color_ok, |ui| {
            actions.changed |= ui
                .selectable_value(&mut settings.color, ColorMode::Color, "Color")
                .changed();
        });
        let mono_ok = !active_caps.monochrome.is_known_unsupported();
        ui.add_enabled_ui(mono_ok, |ui| {
            actions.changed |= ui
                .selectable_value(
                    &mut settings.color,
                    ColorMode::Grayscale,
                    "Escala de grises",
                )
                .changed();
        });
    });

    ui.separator();

    // 4. Papel, Orientación y Escala
    section_label(ui, "Papel y orientación");
    let media_catalog = if active_caps.media_sizes.is_empty() {
        crabpdf_application::printing::MediaSize::standard_catalog()
    } else {
        active_caps.media_sizes.clone()
    };
    let resolved_media = active_caps.resolve_media(settings.media_id.as_deref());
    ui.horizontal(|ui| {
        ui.label(RichText::new("Papel:").small().color(colors.muted));
        egui::ComboBox::from_id_salt("print-paper-size")
            .width((ui.available_width() - 56.0).max(140.0))
            .selected_text(&resolved_media.name)
            .show_ui(ui, |ui| {
                for m in &media_catalog {
                    if ui
                        .selectable_value(&mut settings.media_id, Some(m.id.clone()), &m.name)
                        .changed()
                    {
                        actions.changed = true;
                    }
                }
            });
    });

    let booklet_active = matches!(settings.imposition, ImpositionMode::Booklet { .. });
    ui.add_enabled_ui(!booklet_active, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Orientación:").small().color(colors.muted));
            actions.changed |= ui
                .selectable_value(&mut settings.orientation, Orientation::Auto, "Automática")
                .changed();
            actions.changed |= ui
                .selectable_value(&mut settings.orientation, Orientation::Portrait, "Vertical")
                .changed();
            actions.changed |= ui
                .selectable_value(
                    &mut settings.orientation,
                    Orientation::Landscape,
                    "Horizontal",
                )
                .changed();
        });
    });

    ui.add_space(4.0);
    section_label(ui, "Escala");
    let mut scale_kind = match settings.scale {
        ScaleMode::Fit => 0u8,
        ScaleMode::ShrinkToFit => 1,
        ScaleMode::Actual => 2,
        ScaleMode::CustomPercent(_) => 3,
    };
    let prev_scale_kind = scale_kind;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut scale_kind, 0, "Ajustar");
        ui.selectable_value(&mut scale_kind, 1, "Reducir grandes");
        ui.selectable_value(&mut scale_kind, 2, "Tamaño real");
        ui.selectable_value(&mut scale_kind, 3, "Personalizada");
    });
    if scale_kind != prev_scale_kind {
        settings.scale = match scale_kind {
            0 => ScaleMode::Fit,
            1 => ScaleMode::ShrinkToFit,
            2 => ScaleMode::Actual,
            _ => ScaleMode::CustomPercent(100.0),
        };
        actions.changed = true;
    }
    if let ScaleMode::CustomPercent(ref mut pct) = settings.scale
        && ui
            .add(egui::Slider::new(pct, 10.0..=400.0).suffix(" %"))
            .changed()
    {
        actions.changed = true;
    }
    ui.horizontal_wrapped(|ui| {
        actions.changed |= ui
            .checkbox(&mut settings.auto_rotate, "Rotación automática")
            .changed();
        actions.changed |= ui.checkbox(&mut settings.center, "Centrar").changed();
    });

    ui.separator();

    // 5. Doble cara (capability-aware)
    if !active_caps.is_virtual_pdf {
        section_label(ui, "Doble cara");
        let long_ok = !active_caps.duplex_long_edge.is_known_unsupported();
        let short_ok = !active_caps.duplex_short_edge.is_known_unsupported();
        egui::ComboBox::from_id_salt("print-duplex")
            .width(ui.available_width())
            .selected_text(duplex_label(settings.duplex))
            .show_ui(ui, |ui| {
                actions.changed |= ui
                    .selectable_value(&mut settings.duplex, DuplexMode::Simplex, "Una cara")
                    .changed();
                if long_ok {
                    let suffix = if active_caps.duplex_long_edge == CapabilitySupport::Unknown {
                        " (si el controlador lo admite)"
                    } else {
                        ""
                    };
                    actions.changed |= ui
                        .selectable_value(
                            &mut settings.duplex,
                            DuplexMode::LongEdge,
                            format!("Doble cara · borde largo{suffix}"),
                        )
                        .changed();
                }
                if short_ok {
                    let suffix = if active_caps.duplex_short_edge == CapabilitySupport::Unknown {
                        " (si el controlador lo admite)"
                    } else {
                        ""
                    };
                    actions.changed |= ui
                        .selectable_value(
                            &mut settings.duplex,
                            DuplexMode::ShortEdge,
                            format!("Doble cara · borde corto{suffix}"),
                        )
                        .changed();
                }
                actions.changed |= ui
                    .selectable_value(
                        &mut settings.duplex,
                        DuplexMode::ManualOddFirst,
                        "Dúplex manual · 1.ª pasada (anversos)",
                    )
                    .changed();
                actions.changed |= ui
                    .selectable_value(
                        &mut settings.duplex,
                        DuplexMode::ManualEvenFirst,
                        "Dúplex manual · 2.ª pasada (reversos)",
                    )
                    .changed();
            });
        ui.separator();
    }

    // 6. Distribución y folletos (Imposition)
    section_label(ui, "Distribución por hoja");
    let mut imp_kind = match settings.imposition {
        ImpositionMode::Standard => 0u8,
        ImpositionMode::Nup { .. } => 1,
        ImpositionMode::Booklet { .. } => 2,
    };
    let prev_imp = imp_kind;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut imp_kind, 0, "Normal (1)");
        ui.selectable_value(&mut imp_kind, 1, "Varias por hoja");
        ui.selectable_value(&mut imp_kind, 2, "Folleto");
    });
    if imp_kind != prev_imp {
        settings.imposition = match imp_kind {
            0 => ImpositionMode::Standard,
            1 => ImpositionMode::Nup {
                layout: NupLayout::Two,
                order: NupOrder::LeftToRightTopToBottom,
                draw_borders: false,
            },
            _ => ImpositionMode::Booklet {
                binding: BookletBinding::Left,
                subset: BookletSubset::BothSides,
            },
        };
        actions.changed = true;
    }
    match &mut settings.imposition {
        ImpositionMode::Standard => {}
        ImpositionMode::Nup {
            layout,
            order,
            draw_borders,
        } => {
            ui.horizontal_wrapped(|ui| {
                for &opt in &[
                    NupLayout::Two,
                    NupLayout::Four,
                    NupLayout::Six,
                    NupLayout::Nine,
                    NupLayout::Sixteen,
                ] {
                    actions.changed |= ui
                        .selectable_value(layout, opt, opt.count().to_string())
                        .changed();
                }
            });
            egui::ComboBox::from_id_salt("print-nup-order")
                .width(ui.available_width())
                .selected_text(order.label())
                .show_ui(ui, |ui| {
                    for opt in [
                        NupOrder::LeftToRightTopToBottom,
                        NupOrder::RightToLeftTopToBottom,
                        NupOrder::TopToBottomLeftToRight,
                        NupOrder::TopToBottomRightToLeft,
                    ] {
                        actions.changed |= ui.selectable_value(order, opt, opt.label()).changed();
                    }
                });
            actions.changed |= ui
                .checkbox(draw_borders, "Dibujar bordes entre páginas")
                .changed();
        }
        ImpositionMode::Booklet { binding, subset } => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Encuadernación:").small().color(colors.muted));
                actions.changed |= ui
                    .selectable_value(binding, BookletBinding::Left, "Izquierda")
                    .changed();
                actions.changed |= ui
                    .selectable_value(binding, BookletBinding::Right, "Derecha")
                    .changed();
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Caras:").small().color(colors.muted));
                actions.changed |= ui
                    .selectable_value(subset, BookletSubset::BothSides, "Ambas")
                    .changed();
                actions.changed |= ui
                    .selectable_value(subset, BookletSubset::FrontOnly, "Anversos")
                    .changed();
                actions.changed |= ui
                    .selectable_value(subset, BookletSubset::BackOnly, "Reversos")
                    .changed();
            });
        }
    }

    ui.separator();

    // 7. Opciones avanzadas (Calidad, márgenes, encuadernación, bandeja, motor)
    ui.collapsing("Opciones avanzadas (calidad, márgenes y motor)", |ui| {
        // DPI / Quality
        let dpi_choices: Vec<u32> = if active_caps.resolutions.is_empty() {
            vec![150, 300, 600, 1200]
        } else {
            active_caps
                .resolutions
                .iter()
                .map(|r| r.effective())
                .collect()
        };
        let effective_dpi = active_caps.resolve_dpi(settings.dpi);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Resolución:").small().color(colors.muted));
            egui::ComboBox::from_id_salt("print-dpi")
                .width(120.0)
                .selected_text(format!("{effective_dpi} DPI"))
                .show_ui(ui, |ui| {
                    actions.changed |= ui
                        .selectable_value(&mut settings.dpi, None, "Automática")
                        .changed();
                    for dpi in dpi_choices {
                        actions.changed |= ui
                            .selectable_value(&mut settings.dpi, Some(dpi), format!("{dpi} DPI"))
                            .changed();
                    }
                });
        });

        // Trays & Media types (only shown if the printer exposes them)
        if !active_caps.trays.is_empty() {
            let tray_label = settings
                .tray_id
                .as_deref()
                .and_then(|id| active_caps.trays.iter().find(|t| t.id == id))
                .map_or("Bandeja automática", |t| t.name.as_str());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Bandeja:").small().color(colors.muted));
                egui::ComboBox::from_id_salt("print-tray")
                    .width((ui.available_width() - 68.0).max(110.0))
                    .selected_text(tray_label)
                    .show_ui(ui, |ui| {
                        actions.changed |= ui
                            .selectable_value(&mut settings.tray_id, None, "Automática")
                            .changed();
                        for tray in &active_caps.trays {
                            actions.changed |= ui
                                .selectable_value(
                                    &mut settings.tray_id,
                                    Some(tray.id.clone()),
                                    &tray.name,
                                )
                                .changed();
                        }
                    });
            });
        }
        if !active_caps.media_types.is_empty() {
            let mt_label = settings
                .media_type_id
                .as_deref()
                .and_then(|id| active_caps.media_types.iter().find(|m| m.id == id))
                .map_or("Tipo predeterminado", |m| m.name.as_str());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tipo de papel:").small().color(colors.muted));
                egui::ComboBox::from_id_salt("print-media-type")
                    .width((ui.available_width() - 92.0).max(100.0))
                    .selected_text(mt_label)
                    .show_ui(ui, |ui| {
                        actions.changed |= ui
                            .selectable_value(&mut settings.media_type_id, None, "Predeterminado")
                            .changed();
                        for mt in &active_caps.media_types {
                            actions.changed |= ui
                                .selectable_value(
                                    &mut settings.media_type_id,
                                    Some(mt.id.clone()),
                                    &mt.name,
                                )
                                .changed();
                        }
                    });
            });
        }

        // Margins
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Márgenes:").small().color(colors.muted));
            actions.changed |= ui
                .selectable_value(&mut settings.margins_preset, MarginsPreset::Default, "Auto")
                .changed();
            actions.changed |= ui
                .selectable_value(&mut settings.margins_preset, MarginsPreset::None, "Ninguno")
                .changed();
            actions.changed |= ui
                .selectable_value(
                    &mut settings.margins_preset,
                    MarginsPreset::Minimum,
                    "Mínimo",
                )
                .changed();
            actions.changed |= ui
                .selectable_value(
                    &mut settings.margins_preset,
                    MarginsPreset::Custom,
                    "Personalizado",
                )
                .changed();
        });
        if settings.margins_preset == MarginsPreset::Custom {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Sup").small());
                actions.changed |= ui
                    .add(
                        egui::DragValue::new(&mut settings.margins_mm.top)
                            .range(0.0..=80.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    )
                    .changed();
                ui.label(RichText::new("Inf").small());
                actions.changed |= ui
                    .add(
                        egui::DragValue::new(&mut settings.margins_mm.bottom)
                            .range(0.0..=80.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    )
                    .changed();
                ui.label(RichText::new("Izq").small());
                actions.changed |= ui
                    .add(
                        egui::DragValue::new(&mut settings.margins_mm.left)
                            .range(0.0..=80.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    )
                    .changed();
                ui.label(RichText::new("Der").small());
                actions.changed |= ui
                    .add(
                        egui::DragValue::new(&mut settings.margins_mm.right)
                            .range(0.0..=80.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    )
                    .changed();
            });
        }

        // Binding gutter (books & scientific papers)
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Encuadernación:").small().color(colors.muted));
            actions.changed |= ui
                .add(
                    egui::DragValue::new(&mut settings.gutter.width_mm)
                        .range(0.0..=40.0)
                        .speed(0.5)
                        .suffix(" mm"),
                )
                .changed();
            if settings.gutter.width_mm > 0.0 {
                actions.changed |= ui
                    .selectable_value(&mut settings.gutter.edge, GutterEdge::Left, "Izq.")
                    .changed();
                actions.changed |= ui
                    .selectable_value(&mut settings.gutter.edge, GutterEdge::Top, "Sup.")
                    .changed();
                actions.changed |= ui
                    .checkbox(&mut settings.gutter.mirror_on_duplex, "Alternar")
                    .on_hover_text("Alternar el margen interior en anverso y reverso")
                    .changed();
            }
        });

        // Borderless + Annotations + Vector/Raster backend
        ui.add_space(4.0);
        if !active_caps.borderless.is_known_unsupported() {
            actions.changed |= ui
                .checkbox(&mut settings.borderless, "Impresión sin bordes")
                .changed();
        }
        actions.changed |= ui
            .checkbox(
                &mut settings.include_annotations,
                "Incluir anotaciones y marcas",
            )
            .changed();
        if !active_caps.is_virtual_pdf {
            actions.changed |= ui
                .checkbox(
                    &mut settings.print_as_image,
                    "Imprimir como imagen (rasterizado por franjas)",
                )
                .changed();
            ui.add_enabled_ui(!settings.print_as_image, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Motor:").small().color(colors.muted));
                    actions.changed |= ui
                        .selectable_value(&mut settings.backend, BackendPolicy::Auto, "Automático")
                        .changed();
                    actions.changed |= ui
                        .selectable_value(&mut settings.backend, BackendPolicy::Vector, "Vectorial")
                        .changed();
                    actions.changed |= ui
                        .selectable_value(
                            &mut settings.backend,
                            BackendPolicy::Raster,
                            "Rasterizado",
                        )
                        .changed();
                });
            });
        }
    });

    // Warnings from PrintPlan capability reconciliation
    if let Some(p) = plan
        && !p.warnings.is_empty()
    {
        ui.add_space(6.0);
        for warning in &p.warnings {
            ui.colored_label(ui.visuals().warn_fg_color, RichText::new(warning).small());
        }
    }

    actions
}

fn section_label(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).strong());
    ui.add_space(2.0);
}

fn duplex_label(mode: DuplexMode) -> &'static str {
    match mode {
        DuplexMode::Simplex => "Una cara",
        DuplexMode::LongEdge => "Doble cara · borde largo",
        DuplexMode::ShortEdge => "Doble cara · borde corto",
        DuplexMode::ManualOddFirst => "Dúplex manual · 1.ª pasada (anversos)",
        DuplexMode::ManualEvenFirst => "Dúplex manual · 2.ª pasada (reversos)",
    }
}
