//! Print settings, per-printer profiles, and CLI print-settings parser.
use crabpdf_core::document::Bounds;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSelection {
    #[default]
    All,
    Current,
    Custom(String),
    SelectedRegion {
        page: usize,
        bounds: Bounds,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSubset {
    #[default]
    All,
    Odd,
    Even,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    Actual,
    #[default]
    Fit,
    ShrinkToFit,
    CustomPercent(f32),
}

impl ScaleMode {
    pub fn sanitized(self) -> Self {
        match self {
            Self::CustomPercent(pct) if pct.is_finite() => {
                Self::CustomPercent(pct.clamp(10.0, 400.0))
            }
            Self::CustomPercent(_) => Self::CustomPercent(100.0),
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Color,
    Grayscale,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplexMode {
    #[default]
    Simplex,
    LongEdge,
    ShortEdge,
    ManualOddFirst,
    ManualEvenFirst,
}

impl DuplexMode {
    pub fn is_automatic_duplex(self) -> bool {
        matches!(self, Self::LongEdge | Self::ShortEdge)
    }

    pub fn is_manual_duplex(self) -> bool {
        matches!(self, Self::ManualOddFirst | Self::ManualEvenFirst)
    }

    pub fn is_two_sided(self) -> bool {
        !matches!(self, Self::Simplex)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NupLayout {
    #[default]
    One,
    Two,
    Four,
    Six,
    Nine,
    Sixteen,
}

impl NupLayout {
    pub const ALL: &'static [Self] = &[
        Self::One,
        Self::Two,
        Self::Four,
        Self::Six,
        Self::Nine,
        Self::Sixteen,
    ];

    pub const fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
            Self::Six => 6,
            Self::Nine => 9,
            Self::Sixteen => 16,
        }
    }

    /// Returns `(columns, rows)` suited to sheet aspect ratio.
    pub const fn grid(self, landscape_sheet: bool) -> (usize, usize) {
        match (self, landscape_sheet) {
            (Self::One, _) => (1, 1),
            (Self::Two, true) => (2, 1),
            (Self::Two, false) => (1, 2),
            (Self::Four, _) => (2, 2),
            (Self::Six, true) => (3, 2),
            (Self::Six, false) => (2, 3),
            (Self::Nine, _) => (3, 3),
            (Self::Sixteen, _) => (4, 4),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::One => "1 por hoja",
            Self::Two => "2 por hoja",
            Self::Four => "4 por hoja",
            Self::Six => "6 por hoja",
            Self::Nine => "9 por hoja",
            Self::Sixteen => "16 por hoja",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NupOrder {
    #[default]
    LeftToRightTopToBottom,
    RightToLeftTopToBottom,
    TopToBottomLeftToRight,
    TopToBottomRightToLeft,
}

impl NupOrder {
    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftToRightTopToBottom => "Horizontal (izq. → der.)",
            Self::RightToLeftTopToBottom => "Horizontal inverso (der. → izq.)",
            Self::TopToBottomLeftToRight => "Vertical (izq. → der.)",
            Self::TopToBottomRightToLeft => "Vertical inverso (der. → izq.)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookletBinding {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookletSubset {
    #[default]
    BothSides,
    FrontOnly,
    BackOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpositionMode {
    #[default]
    Standard,
    Nup {
        layout: NupLayout,
        order: NupOrder,
        draw_borders: bool,
    },
    Booklet {
        binding: BookletBinding,
        subset: BookletSubset,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarginsPreset {
    #[default]
    Default,
    None,
    Minimum,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarginsMm {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Default for MarginsMm {
    fn default() -> Self {
        Self::uniform(0.0)
    }
}

impl MarginsMm {
    pub const fn uniform(mm: f64) -> Self {
        Self {
            top: mm,
            right: mm,
            bottom: mm,
            left: mm,
        }
    }

    pub fn clamped(self) -> Self {
        let c = |v: f64| {
            if v.is_finite() {
                v.clamp(0.0, 100.0)
            } else {
                0.0
            }
        };
        Self {
            top: c(self.top),
            right: c(self.right),
            bottom: c(self.bottom),
            left: c(self.left),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GutterEdge {
    #[default]
    Left,
    Top,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BindingGutterMm {
    pub width_mm: f64,
    pub edge: GutterEdge,
    pub mirror_on_duplex: bool,
}

impl Default for BindingGutterMm {
    fn default() -> Self {
        Self {
            width_mm: 0.0,
            edge: GutterEdge::Left,
            mirror_on_duplex: true,
        }
    }
}

impl BindingGutterMm {
    pub fn clamped(self) -> Self {
        Self {
            width_mm: if self.width_mm.is_finite() {
                self.width_mm.clamp(0.0, 60.0)
            } else {
                0.0
            },
            edge: self.edge,
            mirror_on_duplex: self.mirror_on_duplex,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendPolicy {
    #[default]
    Auto,
    Vector,
    Raster,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    pub printer_name: String,
    pub selection: PageSelection,
    pub subset: PageSubset,
    pub reverse_order: bool,
    pub copies: u32,
    pub collate: bool,
    pub color: ColorMode,
    pub duplex: DuplexMode,
    pub orientation: Orientation,
    pub scale: ScaleMode,
    pub auto_rotate: bool,
    pub center: bool,
    pub media_id: Option<String>,
    pub tray_id: Option<String>,
    pub media_type_id: Option<String>,
    pub dpi: Option<u32>,
    pub borderless: bool,
    pub margins_preset: MarginsPreset,
    pub margins_mm: MarginsMm,
    pub gutter: BindingGutterMm,
    pub imposition: ImpositionMode,
    pub include_annotations: bool,
    pub print_as_image: bool,
    pub backend: BackendPolicy,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            printer_name: String::new(),
            selection: PageSelection::All,
            subset: PageSubset::All,
            reverse_order: false,
            copies: 1,
            collate: true,
            color: ColorMode::Color,
            duplex: DuplexMode::Simplex,
            orientation: Orientation::Auto,
            scale: ScaleMode::Fit,
            auto_rotate: true,
            center: true,
            media_id: None,
            tray_id: None,
            media_type_id: None,
            dpi: None,
            borderless: false,
            margins_preset: MarginsPreset::Default,
            margins_mm: MarginsMm::default(),
            gutter: BindingGutterMm::default(),
            imposition: ImpositionMode::Standard,
            include_annotations: true,
            print_as_image: false,
            backend: BackendPolicy::Auto,
        }
    }
}

/// Persistent per-printer preference profile stored in Preferences TOML.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrinterProfile {
    pub printer_name: String,
    pub media_id: Option<String>,
    pub tray_id: Option<String>,
    pub media_type_id: Option<String>,
    pub dpi: Option<u32>,
    pub color: ColorMode,
    pub duplex: DuplexMode,
    pub orientation: Orientation,
    pub scale_percent_milli: Option<u32>,
    pub scale_kind: ProfileScaleKind,
    pub auto_rotate: bool,
    pub center: bool,
    pub borderless: bool,
    pub include_annotations: bool,
    pub print_as_image: bool,
    pub backend: BackendPolicy,
    pub gutter_tenth_mm: u16,
    pub gutter_mirror: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileScaleKind {
    Actual,
    #[default]
    Fit,
    ShrinkToFit,
    Custom,
}

impl Default for PrinterProfile {
    fn default() -> Self {
        Self {
            printer_name: String::new(),
            media_id: None,
            tray_id: None,
            media_type_id: None,
            dpi: None,
            color: ColorMode::Color,
            duplex: DuplexMode::Simplex,
            orientation: Orientation::Auto,
            scale_percent_milli: None,
            scale_kind: ProfileScaleKind::Fit,
            auto_rotate: true,
            center: true,
            borderless: false,
            include_annotations: true,
            print_as_image: false,
            backend: BackendPolicy::Auto,
            gutter_tenth_mm: 0,
            gutter_mirror: true,
        }
    }
}

impl PrinterProfile {
    pub fn from_settings(settings: &PrintSettings) -> Self {
        let (scale_kind, scale_percent_milli) = match settings.scale.sanitized() {
            ScaleMode::Actual => (ProfileScaleKind::Actual, None),
            ScaleMode::Fit => (ProfileScaleKind::Fit, None),
            ScaleMode::ShrinkToFit => (ProfileScaleKind::ShrinkToFit, None),
            ScaleMode::CustomPercent(pct) => (
                ProfileScaleKind::Custom,
                Some((pct * 1000.0).round() as u32),
            ),
        };
        Self {
            printer_name: settings.printer_name.clone(),
            media_id: settings.media_id.clone(),
            tray_id: settings.tray_id.clone(),
            media_type_id: settings.media_type_id.clone(),
            dpi: settings.dpi,
            color: settings.color,
            duplex: settings.duplex,
            orientation: settings.orientation,
            scale_percent_milli,
            scale_kind,
            auto_rotate: settings.auto_rotate,
            center: settings.center,
            borderless: settings.borderless,
            include_annotations: settings.include_annotations,
            print_as_image: settings.print_as_image,
            backend: settings.backend,
            gutter_tenth_mm: (settings.gutter.clamped().width_mm * 10.0).round() as u16,
            gutter_mirror: settings.gutter.mirror_on_duplex,
        }
    }

    pub fn apply_to(&self, settings: &mut PrintSettings) {
        settings.media_id = self.media_id.clone();
        settings.tray_id = self.tray_id.clone();
        settings.media_type_id = self.media_type_id.clone();
        settings.dpi = self.dpi;
        settings.color = self.color;
        settings.duplex = self.duplex;
        settings.orientation = self.orientation;
        settings.scale = match self.scale_kind {
            ProfileScaleKind::Actual => ScaleMode::Actual,
            ProfileScaleKind::Fit => ScaleMode::Fit,
            ProfileScaleKind::ShrinkToFit => ScaleMode::ShrinkToFit,
            ProfileScaleKind::Custom => ScaleMode::CustomPercent(
                self.scale_percent_milli.unwrap_or(100_000) as f32 / 1000.0,
            )
            .sanitized(),
        };
        settings.auto_rotate = self.auto_rotate;
        settings.center = self.center;
        settings.borderless = self.borderless;
        settings.include_annotations = self.include_annotations;
        settings.print_as_image = self.print_as_image;
        settings.backend = self.backend;
        settings.gutter.width_mm = f64::from(self.gutter_tenth_mm) / 10.0;
        settings.gutter.mirror_on_duplex = self.gutter_mirror;
    }
}

/// Parses comma-separated CLI print tokens (compatible with SumatraPDF-style
/// `-print-settings` tokens plus CrabPDF extensions like `dpi=`, `nup=`, `booklet`, `raster`).
pub fn parse_cli_print_settings(raw: &str, settings: &mut PrintSettings) -> Result<(), String> {
    let mut range_tokens = Vec::new();
    for token in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "even" => settings.subset = PageSubset::Even,
            "odd" => settings.subset = PageSubset::Odd,
            "fit" => settings.scale = ScaleMode::Fit,
            "shrink" => settings.scale = ScaleMode::ShrinkToFit,
            "noscale" | "actual" => settings.scale = ScaleMode::Actual,
            "portrait" => settings.orientation = Orientation::Portrait,
            "landscape" => settings.orientation = Orientation::Landscape,
            "auto" => settings.orientation = Orientation::Auto,
            "color" => settings.color = ColorMode::Color,
            "monochrome" | "grayscale" => settings.color = ColorMode::Grayscale,
            "duplex" | "duplexlong" => settings.duplex = DuplexMode::LongEdge,
            "duplexshort" => settings.duplex = DuplexMode::ShortEdge,
            "simplex" => settings.duplex = DuplexMode::Simplex,
            "reverse" => settings.reverse_order = true,
            "booklet" => {
                settings.imposition = ImpositionMode::Booklet {
                    binding: BookletBinding::Left,
                    subset: BookletSubset::BothSides,
                };
            }
            "raster" | "image" | "as-image" | "asimage" => {
                settings.print_as_image = true;
                settings.backend = BackendPolicy::Raster;
            }
            "vector" => {
                settings.print_as_image = false;
                settings.backend = BackendPolicy::Vector;
            }
            "noannotations" | "no-annotations" => settings.include_annotations = false,
            "annotations" => settings.include_annotations = true,
            "borderless" => settings.borderless = true,
            _ if lower.ends_with('x')
                && lower[..lower.len() - 1].chars().all(|c| c.is_ascii_digit()) =>
            {
                let copies = lower[..lower.len() - 1]
                    .parse::<u32>()
                    .ok()
                    .filter(|&c| (1..=999).contains(&c))
                    .ok_or_else(|| format!("Número de copias inválido: {token}"))?;
                settings.copies = copies;
            }
            _ if lower.starts_with("copies=") => {
                let copies = lower["copies=".len()..]
                    .parse::<u32>()
                    .ok()
                    .filter(|&c| (1..=999).contains(&c))
                    .ok_or_else(|| format!("Número de copias inválido: {token}"))?;
                settings.copies = copies;
            }
            _ if lower.starts_with("scale=") => {
                let pct = lower["scale=".len()..]
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .ok()
                    .filter(|p| p.is_finite() && (10.0..=400.0).contains(p))
                    .ok_or_else(|| format!("Escala inválida (10–400): {token}"))?;
                settings.scale = ScaleMode::CustomPercent(pct);
            }
            _ if lower.starts_with("dpi=") => {
                let dpi = lower["dpi=".len()..]
                    .parse::<u32>()
                    .ok()
                    .filter(|&d| (72..=2400).contains(&d))
                    .ok_or_else(|| format!("Resolución DPI inválida (72–2400): {token}"))?;
                settings.dpi = Some(dpi);
            }
            _ if lower.starts_with("bin=") => {
                let tray = token[4..].trim();
                if tray.is_empty() {
                    return Err("La bandeja bin= no puede estar vacía.".into());
                }
                settings.tray_id = Some(tray.to_owned());
            }
            _ if lower.starts_with("paper=") => {
                let paper = token[6..].trim();
                if paper.is_empty() {
                    return Err("El papel paper= no puede estar vacío.".into());
                }
                let normalized = match paper.to_ascii_lowercase().as_str() {
                    "a4" => "iso_a4_210x297mm",
                    "a3" => "iso_a3_297x420mm",
                    "a5" => "iso_a5_148x210mm",
                    "a0" => "iso_a0_841x1189mm",
                    "letter" | "carta" => "na_letter_8.5x11in",
                    "legal" | "oficio" => "na_legal_8.5x14in",
                    _ => paper,
                };
                settings.media_id = Some(normalized.to_owned());
            }
            _ if lower.starts_with("nup=") => {
                let n = lower["nup=".len()..]
                    .parse::<u8>()
                    .map_err(|_| format!("Valor nup inválido: {token}"))?;
                let layout = match n {
                    1 => NupLayout::One,
                    2 => NupLayout::Two,
                    4 => NupLayout::Four,
                    6 => NupLayout::Six,
                    9 => NupLayout::Nine,
                    16 => NupLayout::Sixteen,
                    _ => return Err("nup admite únicamente 1, 2, 4, 6, 9 o 16.".into()),
                };
                settings.imposition = if layout == NupLayout::One {
                    ImpositionMode::Standard
                } else {
                    ImpositionMode::Nup {
                        layout,
                        order: NupOrder::LeftToRightTopToBottom,
                        draw_borders: false,
                    }
                };
            }
            _ if token
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == ' ') =>
            {
                range_tokens.push(token);
            }
            _ => {
                return Err(format!(
                    "Opción de impresión desconocida en --print-settings: {token}"
                ));
            }
        }
    }
    if !range_tokens.is_empty() {
        settings.selection = PageSelection::Custom(range_tokens.join(","));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_print_settings_parses_ranges_and_options() {
        let mut settings = PrintSettings::default();
        parse_cli_print_settings(
            "1-3,5,odd,shrink,landscape,monochrome,duplexshort,2x,bin=Tray 2,dpi=600,nup=4",
            &mut settings,
        )
        .unwrap();
        assert_eq!(settings.selection, PageSelection::Custom("1-3,5".into()));
        assert_eq!(settings.subset, PageSubset::Odd);
        assert_eq!(settings.scale, ScaleMode::ShrinkToFit);
        assert_eq!(settings.orientation, Orientation::Landscape);
        assert_eq!(settings.color, ColorMode::Grayscale);
        assert_eq!(settings.duplex, DuplexMode::ShortEdge);
        assert_eq!(settings.copies, 2);
        assert_eq!(settings.tray_id.as_deref(), Some("Tray 2"));
        assert_eq!(settings.dpi, Some(600));
        assert!(matches!(
            settings.imposition,
            ImpositionMode::Nup {
                layout: NupLayout::Four,
                ..
            }
        ));
    }

    #[test]
    fn printer_profile_roundtrips_settings() {
        let mut settings = PrintSettings {
            printer_name: "Laser".into(),
            color: ColorMode::Grayscale,
            duplex: DuplexMode::LongEdge,
            scale: ScaleMode::CustomPercent(85.0),
            dpi: Some(600),
            include_annotations: false,
            ..Default::default()
        };
        settings.gutter.width_mm = 12.5;
        let profile = PrinterProfile::from_settings(&settings);
        let mut target = PrintSettings::default();
        profile.apply_to(&mut target);
        assert_eq!(target.color, ColorMode::Grayscale);
        assert_eq!(target.duplex, DuplexMode::LongEdge);
        assert_eq!(target.scale, ScaleMode::CustomPercent(85.0));
        assert_eq!(target.dpi, Some(600));
        assert!(!target.include_annotations);
        assert!((target.gutter.width_mm - 12.5).abs() < 1e-6);
    }
}
