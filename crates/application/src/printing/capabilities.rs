//! Platform-agnostic printer capability model distinguishing supported,
//! unsupported, and unknown hardware features.
use serde::{Deserialize, Serialize};

use super::settings::{ColorMode, DuplexMode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilitySupport {
    Supported,
    Unsupported,
    #[default]
    Unknown,
}

impl CapabilitySupport {
    pub fn is_known_unsupported(self) -> bool {
        self == Self::Unsupported
    }

    pub fn is_known_supported(self) -> bool {
        self == Self::Supported
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrinterStatus {
    Ready,
    Busy,
    Offline,
    Paused,
    Error,
    #[default]
    Unknown,
}

impl PrinterStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Lista",
            Self::Busy => "Ocupada",
            Self::Offline => "Sin conexión",
            Self::Paused => "Pausada",
            Self::Error => "Con error",
            Self::Unknown => "Estado desconocido",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectMm {
    pub left_mm: f64,
    pub top_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl RectMm {
    pub fn new(left_mm: f64, top_mm: f64, width_mm: f64, height_mm: f64) -> Self {
        Self {
            left_mm,
            top_mm,
            width_mm,
            height_mm,
        }
    }

    pub fn full_sheet(width_mm: f64, height_mm: f64) -> Self {
        Self {
            left_mm: 0.0,
            top_mm: 0.0,
            width_mm,
            height_mm,
        }
    }

    pub fn inset(width_mm: f64, height_mm: f64, margin_mm: f64) -> Self {
        let m = margin_mm.max(0.0).min(width_mm * 0.4).min(height_mm * 0.4);
        Self {
            left_mm: m,
            top_mm: m,
            width_mm: (width_mm - 2.0 * m).max(1.0),
            height_mm: (height_mm - 2.0 * m).max(1.0),
        }
    }

    pub fn right_margin_mm(self, sheet_width_mm: f64) -> f64 {
        (sheet_width_mm - self.left_mm - self.width_mm).max(0.0)
    }

    pub fn bottom_margin_mm(self, sheet_height_mm: f64) -> f64 {
        (sheet_height_mm - self.top_mm - self.height_mm).max(0.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaSize {
    pub id: String,
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imageable_mm: Option<RectMm>,
}

impl MediaSize {
    pub fn a4() -> Self {
        Self {
            id: "iso_a4_210x297mm".into(),
            name: "A4 (210 × 297 mm)".into(),
            width_mm: 210.0,
            height_mm: 297.0,
            imageable_mm: None,
        }
    }

    pub fn letter() -> Self {
        Self {
            id: "na_letter_8.5x11in".into(),
            name: "Carta (215.9 × 279.4 mm)".into(),
            width_mm: 215.9,
            height_mm: 279.4,
            imageable_mm: None,
        }
    }

    pub fn legal() -> Self {
        Self {
            id: "na_legal_8.5x14in".into(),
            name: "Oficio / Legal (215.9 × 355.6 mm)".into(),
            width_mm: 215.9,
            height_mm: 355.6,
            imageable_mm: None,
        }
    }

    pub fn a3() -> Self {
        Self {
            id: "iso_a3_297x420mm".into(),
            name: "A3 (297 × 420 mm)".into(),
            width_mm: 297.0,
            height_mm: 420.0,
            imageable_mm: None,
        }
    }

    pub fn a5() -> Self {
        Self {
            id: "iso_a5_148x210mm".into(),
            name: "A5 (148 × 210 mm)".into(),
            width_mm: 148.0,
            height_mm: 210.0,
            imageable_mm: None,
        }
    }

    pub fn a0() -> Self {
        Self {
            id: "iso_a0_841x1189mm".into(),
            name: "A0 (841 × 1189 mm)".into(),
            width_mm: 841.0,
            height_mm: 1189.0,
            imageable_mm: None,
        }
    }

    pub fn standard_catalog() -> Vec<Self> {
        vec![
            Self::a4(),
            Self::letter(),
            Self::legal(),
            Self::a5(),
            Self::a3(),
            Self::a0(),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperTray {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaType {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ResolutionDpi {
    pub x: u32,
    pub y: u32,
}

impl ResolutionDpi {
    pub const fn uniform(dpi: u32) -> Self {
        Self { x: dpi, y: dpi }
    }

    pub fn effective(self) -> u32 {
        self.x.max(self.y).clamp(72, 2400)
    }

    pub fn label(self) -> String {
        if self.x == self.y {
            format!("{} DPI", self.x)
        } else {
            format!("{}×{} DPI", self.x, self.y)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputFormat {
    Pdf,
    Xps,
    Raster,
    PostScript,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrinterCapabilities {
    pub printer_name: String,
    pub display_name: String,
    pub is_default: bool,
    pub is_virtual_pdf: bool,
    pub status: PrinterStatus,
    pub media_sizes: Vec<MediaSize>,
    pub default_media_id: Option<String>,
    pub resolutions: Vec<ResolutionDpi>,
    pub default_dpi: Option<ResolutionDpi>,
    pub trays: Vec<PaperTray>,
    pub media_types: Vec<MediaType>,
    pub max_copies: Option<u32>,
    pub collate: CapabilitySupport,
    pub color: CapabilitySupport,
    pub monochrome: CapabilitySupport,
    pub duplex_long_edge: CapabilitySupport,
    pub duplex_short_edge: CapabilitySupport,
    pub borderless: CapabilitySupport,
    pub supported_formats: Vec<InputFormat>,
}

impl PrinterCapabilities {
    /// Conservative fallback when a driver cannot report capabilities:
    /// leaves hardware features explicitly `Unknown` rather than fabricating support.
    pub fn unknown(printer_name: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            printer_name: printer_name.into(),
            display_name: display_name.into(),
            is_default: false,
            is_virtual_pdf: false,
            status: PrinterStatus::Unknown,
            media_sizes: Vec::new(),
            default_media_id: None,
            resolutions: Vec::new(),
            default_dpi: None,
            trays: Vec::new(),
            media_types: Vec::new(),
            max_copies: None,
            collate: CapabilitySupport::Unknown,
            color: CapabilitySupport::Unknown,
            monochrome: CapabilitySupport::Unknown,
            duplex_long_edge: CapabilitySupport::Unknown,
            duplex_short_edge: CapabilitySupport::Unknown,
            borderless: CapabilitySupport::Unknown,
            supported_formats: Vec::new(),
        }
    }

    /// Virtual target for exporting a composed PDF via CrabPDF's Save-as-PDF path.
    pub fn save_as_pdf() -> Self {
        Self {
            printer_name: "__crabpdf_save_pdf__".into(),
            display_name: "Guardar como PDF".into(),
            is_default: false,
            is_virtual_pdf: true,
            status: PrinterStatus::Ready,
            media_sizes: MediaSize::standard_catalog(),
            default_media_id: Some(MediaSize::a4().id),
            resolutions: vec![
                ResolutionDpi::uniform(150),
                ResolutionDpi::uniform(300),
                ResolutionDpi::uniform(600),
            ],
            default_dpi: Some(ResolutionDpi::uniform(300)),
            trays: Vec::new(),
            media_types: Vec::new(),
            max_copies: Some(1),
            collate: CapabilitySupport::Unsupported,
            color: CapabilitySupport::Supported,
            monochrome: CapabilitySupport::Supported,
            duplex_long_edge: CapabilitySupport::Unsupported,
            duplex_short_edge: CapabilitySupport::Unsupported,
            borderless: CapabilitySupport::Supported,
            supported_formats: vec![InputFormat::Pdf],
        }
    }

    pub fn supports_color(&self, mode: ColorMode) -> CapabilitySupport {
        match mode {
            ColorMode::Color => self.color,
            ColorMode::Grayscale => self.monochrome,
        }
    }

    pub fn supports_duplex(&self, mode: DuplexMode) -> CapabilitySupport {
        match mode {
            DuplexMode::Simplex | DuplexMode::ManualOddFirst | DuplexMode::ManualEvenFirst => {
                CapabilitySupport::Supported
            }
            DuplexMode::LongEdge => self.duplex_long_edge,
            DuplexMode::ShortEdge => self.duplex_short_edge,
        }
    }

    pub fn accepts_pdf_directly(&self) -> bool {
        self.supported_formats.contains(&InputFormat::Pdf)
    }

    pub fn effective_max_copies(&self) -> u32 {
        self.max_copies.unwrap_or(999).clamp(1, 9999)
    }

    pub fn resolve_media(&self, requested_id: Option<&str>) -> MediaSize {
        if let Some(id) = requested_id {
            if let Some(found) = self
                .media_sizes
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(id) || m.name.eq_ignore_ascii_case(id))
            {
                return found.clone();
            }
            if let Some(found) = MediaSize::standard_catalog()
                .into_iter()
                .find(|m| m.id.eq_ignore_ascii_case(id) || m.name.eq_ignore_ascii_case(id))
            {
                return found;
            }
        }
        if let Some(default_id) = &self.default_media_id
            && let Some(found) = self.media_sizes.iter().find(|m| m.id == *default_id)
        {
            return found.clone();
        }
        self.media_sizes
            .first()
            .cloned()
            .unwrap_or_else(MediaSize::a4)
    }

    pub fn resolve_dpi(&self, requested_dpi: Option<u32>) -> u32 {
        if let Some(dpi) = requested_dpi {
            let clamped = dpi.clamp(72, 2400);
            if self.resolutions.is_empty() {
                return clamped;
            }
            // Pick closest supported resolution reported by the printer.
            return self
                .resolutions
                .iter()
                .map(|r| r.effective())
                .min_by_key(|&supported| supported.abs_diff(clamped))
                .unwrap_or(clamped);
        }
        self.default_dpi
            .map(ResolutionDpi::effective)
            .or_else(|| {
                self.resolutions
                    .iter()
                    .map(|r| r.effective())
                    .min_by_key(|&d| d.abs_diff(300))
            })
            .unwrap_or(300)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_capabilities_never_claim_unverified_hardware_support() {
        let caps = PrinterCapabilities::unknown("Generic", "Generic");
        assert_eq!(caps.color, CapabilitySupport::Unknown);
        assert_eq!(caps.duplex_long_edge, CapabilitySupport::Unknown);
        assert_eq!(caps.duplex_short_edge, CapabilitySupport::Unknown);
        assert_eq!(caps.collate, CapabilitySupport::Unknown);
        assert_eq!(caps.borderless, CapabilitySupport::Unknown);
        assert!(!caps.accepts_pdf_directly());
    }

    #[test]
    fn dpi_resolution_picks_closest_supported_value() {
        let mut caps = PrinterCapabilities::unknown("Laser", "Laser");
        caps.resolutions = vec![ResolutionDpi::uniform(300), ResolutionDpi::uniform(600)];
        caps.default_dpi = Some(ResolutionDpi::uniform(600));
        assert_eq!(caps.resolve_dpi(None), 600);
        assert_eq!(caps.resolve_dpi(Some(150)), 300);
        assert_eq!(caps.resolve_dpi(Some(500)), 600);
        assert_eq!(caps.resolve_dpi(Some(1200)), 600);
    }
}
