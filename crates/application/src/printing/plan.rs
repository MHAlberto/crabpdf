//! Single-source-of-truth PrintPlan and explicit PrintJobState machine.
use crabpdf_core::document::{DocumentId, PageSize};
use serde::{Deserialize, Serialize};

use super::capabilities::{CapabilitySupport, PrinterCapabilities, RectMm};
use super::imposition::{ImpositionInput, PhysicalSheet, SheetFace, impose_sheets};
use super::ranges::resolve_pages;
use super::settings::{
    BackendPolicy, BindingGutterMm, ColorMode, DuplexMode, ImpositionMode, MarginsMm,
    MarginsPreset, NupLayout, Orientation, PageSelection, PrintSettings, ScaleMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionBackend {
    /// Original PDF can be streamed directly without full page reconstruction.
    VectorDirectPdf,
    /// Composed PDF preserving vectors, fonts, math formulas, N-up, booklets, margins, and marks.
    VectorComposedPdf,
    /// Bounded-memory banded PDFium rasterization (print-as-image or raster fallback).
    RasterBanded,
    /// Export the planned sheets directly to a user-chosen `.pdf` file.
    SavePdf,
}

impl ExecutionBackend {
    pub const fn label(self) -> &'static str {
        match self {
            Self::VectorDirectPdf => "Vectorial directo (PDF)",
            Self::VectorComposedPdf => "Vectorial compuesto (PDF)",
            Self::RasterBanded => "Rasterizado por franjas (PDFium)",
            Self::SavePdf => "Guardar como PDF",
        }
    }
}

/// Records exactly which operations are executed by CrabPDF vs delegated to the OS driver
/// to prevent double scaling, double rotation, double N-up, or squared copy counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverDelegation {
    pub scaling_in_host: bool,
    pub rotation_in_host: bool,
    pub nup_in_host: bool,
    pub copies_in_driver: bool,
    pub duplex_in_driver: Option<DuplexMode>,
    pub color_in_driver: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrintPlan {
    pub document_id: DocumentId,
    pub document_revision: u64,
    pub printer_name: String,
    pub backend: ExecutionBackend,
    pub delegation: DriverDelegation,
    pub selected_pages: Vec<usize>,
    pub total_document_pages: usize,
    pub paper_id: String,
    pub paper_name: String,
    pub paper_mm: (f64, f64),
    pub landscape_sheet: bool,
    pub printable_rect_mm: RectMm,
    pub margins_mm: MarginsMm,
    pub gutter: BindingGutterMm,
    pub scale: ScaleMode,
    pub effective_dpi: u32,
    pub color: ColorMode,
    pub duplex: DuplexMode,
    pub copies: u32,
    pub collate: bool,
    pub include_annotations: bool,
    pub tray_id: Option<String>,
    pub media_type_id: Option<String>,
    pub borderless: bool,
    pub sheets: Vec<PhysicalSheet>,
    pub total_faces: usize,
    pub total_physical_sheets_with_copies: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct DocumentPrintSource<'a> {
    pub document_id: DocumentId,
    pub revision: u64,
    pub page_sizes_pt: &'a [PageSize],
    pub current_page: usize,
    pub has_unsaved_marks: bool,
    pub is_native_pdf: bool,
}

impl PrintPlan {
    /// Builds an immutable `PrintPlan` shared identically by the preview and print engine.
    pub fn build(
        source: &DocumentPrintSource<'_>,
        settings: &PrintSettings,
        capabilities: &PrinterCapabilities,
    ) -> Result<Self, String> {
        let document_id = source.document_id;
        let document_revision = source.revision;
        let page_sizes_pt = source.page_sizes_pt;
        let current_page_zero_based = source.current_page;
        let has_unsaved_marks = source.has_unsaved_marks;
        let is_native_pdf = source.is_native_pdf;
        let total_document_pages = page_sizes_pt.len();
        let selected_pages = resolve_pages(
            &settings.selection,
            settings.subset,
            settings.reverse_order,
            current_page_zero_based,
            total_document_pages,
        )
        .map_err(str::to_owned)?;

        let mut warnings = Vec::new();
        let media = capabilities.resolve_media(settings.media_id.as_deref());
        let effective_dpi = capabilities.resolve_dpi(settings.dpi);
        if let Some(requested_dpi) = settings.dpi
            && requested_dpi != effective_dpi
        {
            warnings.push(format!(
                "La impresora ajustó la resolución solicitada ({requested_dpi} DPI) a {effective_dpi} DPI."
            ));
        }

        // Resolve color mode against known capabilities.
        let mut color = settings.color;
        if color == ColorMode::Color && capabilities.color == CapabilitySupport::Unsupported {
            color = ColorMode::Grayscale;
            warnings
                .push("Esta impresora solo admite escala de grises; se aplicó monocromo.".into());
        }

        // Resolve duplex mode against known capabilities.
        let mut duplex = settings.duplex;
        if duplex.is_automatic_duplex()
            && capabilities.supports_duplex(duplex) == CapabilitySupport::Unsupported
        {
            duplex = DuplexMode::Simplex;
            warnings.push(
                "La impresora seleccionada no admite dúplex automático; usa una cara o dúplex manual."
                    .into(),
            );
        }

        // Resolve copies against hardware maximum.
        let max_copies = capabilities.effective_max_copies();
        let copies = settings.copies.clamp(1, max_copies);
        if settings.copies > max_copies {
            warnings.push(format!(
                "Número de copias limitado al máximo del dispositivo ({max_copies})."
            ));
        }
        let collate = settings.collate;

        // Determine sheet orientation: Booklet always requires landscape sheet; N-up 2/6 adapts cleanly.
        let first_page = page_sizes_pt
            .get(selected_pages[0])
            .copied()
            .unwrap_or(PageSize {
                width: 595.2756,
                height: 841.8898,
            });
        let landscape_sheet = match settings.imposition {
            ImpositionMode::Booklet { .. } => true,
            ImpositionMode::Nup {
                layout: NupLayout::Two | NupLayout::Six,
                ..
            } => match settings.orientation {
                Orientation::Portrait => false,
                Orientation::Landscape | Orientation::Auto => true,
            },
            _ => match settings.orientation {
                Orientation::Portrait => false,
                Orientation::Landscape => true,
                Orientation::Auto => first_page.width > first_page.height,
            },
        };

        let (short_mm, long_mm) = if media.width_mm <= media.height_mm {
            (media.width_mm, media.height_mm)
        } else {
            (media.height_mm, media.width_mm)
        };
        let paper_mm = if landscape_sheet {
            (long_mm, short_mm)
        } else {
            (short_mm, long_mm)
        };

        let borderless =
            settings.borderless && capabilities.borderless != CapabilitySupport::Unsupported;
        let printable_rect_mm = if borderless {
            RectMm::full_sheet(paper_mm.0, paper_mm.1)
        } else if let Some(img) = media.imageable_mm {
            // Rotate imageable box if sheet orientation flips relative to reported media size.
            let media_is_landscape = media.width_mm > media.height_mm;
            if media_is_landscape == landscape_sheet {
                img
            } else {
                RectMm::new(img.top_mm, img.left_mm, img.height_mm, img.width_mm)
            }
        } else if capabilities.is_virtual_pdf {
            RectMm::full_sheet(paper_mm.0, paper_mm.1)
        } else {
            // Conservative 4.2 mm hardware margin when the driver does not report imageable area.
            RectMm::inset(paper_mm.0, paper_mm.1, 4.2)
        };

        let margins_mm = match settings.margins_preset {
            MarginsPreset::None => MarginsMm::uniform(0.0),
            MarginsPreset::Minimum => MarginsMm::uniform(
                printable_rect_mm
                    .left_mm
                    .max(printable_rect_mm.top_mm)
                    .clamp(0.0, 20.0),
            ),
            MarginsPreset::Default => MarginsMm::default(),
            MarginsPreset::Custom => settings.margins_mm.clamped(),
        };

        let region_crop = match settings.selection {
            PageSelection::SelectedRegion { page, bounds } => Some((page, bounds)),
            _ => None,
        };
        let gutter = settings.gutter.clamped();

        let imposition_input = ImpositionInput {
            selected_pages: &selected_pages,
            page_sizes_pt,
            paper_mm,
            printable_mm: printable_rect_mm,
            margins_mm,
            gutter,
            scale: settings.scale.sanitized(),
            auto_rotate: settings.auto_rotate,
            center: settings.center,
            duplex,
            imposition: settings.imposition,
            region_crop,
        };
        let sheets = impose_sheets(&imposition_input).map_err(str::to_owned)?;
        let total_faces: usize = sheets
            .iter()
            .map(|s| 1 + usize::from(s.back.is_some()))
            .sum();
        let total_physical_sheets_with_copies = sheets.len().saturating_mul(copies as usize);

        // Backend selection policy (Section 8)
        let is_identity_pages = selected_pages.len() == total_document_pages
            && selected_pages.iter().enumerate().all(|(i, &p)| i == p);
        let needs_host_composition = !matches!(settings.imposition, ImpositionMode::Standard)
            || region_crop.is_some()
            || gutter.width_mm > 0.0
            || margins_mm != MarginsMm::default()
            || !settings.include_annotations
            || color == ColorMode::Grayscale
            || matches!(settings.scale, ScaleMode::CustomPercent(_))
            || !is_identity_pages
            || has_unsaved_marks
            || !is_native_pdf;

        let backend = if capabilities.is_virtual_pdf {
            ExecutionBackend::SavePdf
        } else if settings.print_as_image || settings.backend == BackendPolicy::Raster {
            ExecutionBackend::RasterBanded
        } else if settings.backend == BackendPolicy::Vector {
            if needs_host_composition {
                ExecutionBackend::VectorComposedPdf
            } else {
                ExecutionBackend::VectorDirectPdf
            }
        } else {
            // Auto mode: preserve vectors whenever device supports PDF/XPS path.
            if !capabilities.supported_formats.is_empty()
                && !capabilities.accepts_pdf_directly()
                && !capabilities
                    .supported_formats
                    .contains(&super::capabilities::InputFormat::Xps)
            {
                ExecutionBackend::RasterBanded
            } else if needs_host_composition {
                ExecutionBackend::VectorComposedPdf
            } else {
                ExecutionBackend::VectorDirectPdf
            }
        };

        // Never double-apply scaling, rotation, N-up, or copies between host and driver.
        let host_renders_sheets = matches!(
            backend,
            ExecutionBackend::VectorComposedPdf
                | ExecutionBackend::RasterBanded
                | ExecutionBackend::SavePdf
        );
        let copies_in_driver = !capabilities.is_virtual_pdf
            && copies > 1
            && !duplex.is_manual_duplex()
            && (capabilities.collate != CapabilitySupport::Unsupported || !collate);

        let delegation = DriverDelegation {
            scaling_in_host: host_renders_sheets,
            rotation_in_host: host_renders_sheets,
            nup_in_host: !matches!(settings.imposition, ImpositionMode::Standard),
            copies_in_driver,
            duplex_in_driver: duplex.is_automatic_duplex().then_some(duplex),
            color_in_driver: !matches!(backend, ExecutionBackend::RasterBanded),
        };

        Ok(Self {
            document_id,
            document_revision,
            printer_name: if settings.printer_name.is_empty() {
                capabilities.printer_name.clone()
            } else {
                settings.printer_name.clone()
            },
            backend,
            delegation,
            selected_pages,
            total_document_pages,
            paper_id: media.id,
            paper_name: media.name,
            paper_mm,
            landscape_sheet,
            printable_rect_mm,
            margins_mm,
            gutter,
            scale: settings.scale.sanitized(),
            effective_dpi,
            color,
            duplex,
            copies,
            collate,
            include_annotations: settings.include_annotations,
            tray_id: settings.tray_id.clone(),
            media_type_id: settings.media_type_id.clone(),
            borderless,
            sheets,
            total_faces,
            total_physical_sheets_with_copies,
            warnings,
        })
    }

    /// Returns a flat indexed view over all printable faces (for preview navigation).
    pub fn face_at(&self, face_index: usize) -> Option<&SheetFace> {
        let mut cursor = 0;
        for sheet in &self.sheets {
            if cursor == face_index {
                return Some(&sheet.front);
            }
            cursor += 1;
            if let Some(back) = &sheet.back {
                if cursor == face_index {
                    return Some(back);
                }
                cursor += 1;
            }
        }
        None
    }
}

/// Explicit print job lifecycle state machine (Section 16).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintJobState {
    #[default]
    Queued,
    Preparing,
    Rendering,
    Submitting,
    AcceptedBySpooler,
    Printing,
    Completed,
    Cancelling,
    Cancelled,
    Failed,
    Unknown,
}

impl PrintJobState {
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed | Self::Unknown
        )
    }

    pub const fn is_active(self) -> bool {
        !self.is_terminal()
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        match self {
            Self::Queued => matches!(
                next,
                Self::Preparing | Self::Cancelling | Self::Cancelled | Self::Failed
            ),
            Self::Preparing => matches!(
                next,
                Self::Rendering
                    | Self::Submitting
                    | Self::Cancelling
                    | Self::Failed
                    | Self::Unknown
            ),
            Self::Rendering => matches!(
                next,
                Self::Submitting
                    | Self::Completed
                    | Self::Cancelling
                    | Self::Failed
                    | Self::Unknown
            ),
            Self::Submitting => matches!(
                next,
                Self::AcceptedBySpooler
                    | Self::Printing
                    | Self::Completed
                    | Self::Cancelling
                    | Self::Failed
                    | Self::Unknown
            ),
            Self::AcceptedBySpooler => matches!(
                next,
                Self::Printing | Self::Completed | Self::Cancelling | Self::Failed | Self::Unknown
            ),
            Self::Printing => matches!(
                next,
                Self::Completed | Self::Cancelling | Self::Failed | Self::Unknown
            ),
            Self::Cancelling => matches!(
                next,
                Self::Cancelled | Self::Completed | Self::Failed | Self::Unknown
            ),
            Self::Completed | Self::Cancelled | Self::Failed | Self::Unknown => false,
        }
    }

    pub fn transition(&mut self, next: Self) -> Result<(), &'static str> {
        if self.can_transition_to(next) {
            *self = next;
            Ok(())
        } else {
            Err("Transición de estado de trabajo de impresión inválida.")
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Queued => "En cola",
            Self::Preparing => "Preparando documento…",
            Self::Rendering => "Renderizando hojas…",
            Self::Submitting => "Enviando al spooler…",
            Self::AcceptedBySpooler => "Aceptado por la cola del sistema",
            Self::Printing => "Imprimiendo…",
            Self::Completed => "Completado",
            Self::Cancelling => "Cancelando trabajo…",
            Self::Cancelled => "Cancelado",
            Self::Failed => "Error de impresión",
            Self::Unknown => "Estado indeterminado",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printing::capabilities::InputFormat;
    use crate::printing::settings::BookletBinding;

    fn a4_pages(n: usize) -> Vec<PageSize> {
        vec![
            PageSize {
                width: 595.2756,
                height: 841.8898,
            };
            n
        ]
    }

    #[test]
    fn print_plan_never_double_applies_scaling_or_nup() {
        let mut caps = PrinterCapabilities::unknown("Office", "Office");
        caps.supported_formats = vec![InputFormat::Pdf];
        let mut settings = PrintSettings::default();
        settings.imposition = ImpositionMode::Nup {
            layout: NupLayout::Four,
            order: super::super::settings::NupOrder::LeftToRightTopToBottom,
            draw_borders: true,
        };
        let pages = a4_pages(9);
        let source = DocumentPrintSource {
            document_id: 1,
            revision: 0,
            page_sizes_pt: &pages,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let plan = PrintPlan::build(&source, &settings, &caps).unwrap();
        assert_eq!(plan.backend, ExecutionBackend::VectorComposedPdf);
        assert!(plan.delegation.scaling_in_host);
        assert!(plan.delegation.rotation_in_host);
        assert!(plan.delegation.nup_in_host);
        assert_eq!(plan.sheets.len(), 3);
    }

    #[test]
    fn direct_vector_pdf_is_chosen_for_unmodified_full_pdf() {
        let mut caps = PrinterCapabilities::unknown("IPP", "IPP");
        caps.supported_formats = vec![InputFormat::Pdf];
        let settings = PrintSettings::default();
        let pages = a4_pages(4);
        let source = DocumentPrintSource {
            document_id: 1,
            revision: 0,
            page_sizes_pt: &pages,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let plan = PrintPlan::build(&source, &settings, &caps).unwrap();
        assert_eq!(plan.backend, ExecutionBackend::VectorDirectPdf);
        assert!(!plan.delegation.scaling_in_host);
    }

    #[test]
    fn state_machine_enforces_valid_transitions_and_terminal_states() {
        let mut state = PrintJobState::Queued;
        state.transition(PrintJobState::Preparing).unwrap();
        state.transition(PrintJobState::Rendering).unwrap();
        state.transition(PrintJobState::Submitting).unwrap();
        state.transition(PrintJobState::AcceptedBySpooler).unwrap();
        state.transition(PrintJobState::Printing).unwrap();
        state.transition(PrintJobState::Completed).unwrap();
        assert!(state.is_terminal());
        assert!(state.transition(PrintJobState::Printing).is_err());

        let mut cancelling = PrintJobState::Rendering;
        cancelling.transition(PrintJobState::Cancelling).unwrap();
        cancelling.transition(PrintJobState::Cancelled).unwrap();
        assert!(cancelling.is_terminal());
    }

    #[test]
    fn booklet_plan_handles_non_multiples_of_four_and_landscape_paper() {
        let caps = PrinterCapabilities::save_as_pdf();
        let settings = PrintSettings {
            imposition: ImpositionMode::Booklet {
                binding: BookletBinding::Left,
                subset: super::super::settings::BookletSubset::BothSides,
            },
            ..Default::default()
        };
        let pages = a4_pages(5);
        let source = DocumentPrintSource {
            document_id: 1,
            revision: 2,
            page_sizes_pt: &pages,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let plan = PrintPlan::build(&source, &settings, &caps).unwrap();
        assert!(plan.landscape_sheet);
        assert!(plan.paper_mm.0 > plan.paper_mm.1);
        assert_eq!(plan.sheets.len(), 2);
        assert_eq!(plan.total_faces, 4);
        assert_eq!(plan.face_at(0).unwrap().slots[0].source_page, None);
        assert_eq!(plan.face_at(0).unwrap().slots[1].source_page, Some(0));
    }
}
