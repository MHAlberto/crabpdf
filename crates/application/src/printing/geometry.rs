//! Physical print geometry in double-precision millimeters and PDF points (1 pt = 1/72 in).
use crabpdf_core::document::Bounds;
use serde::{Deserialize, Serialize};

use super::capabilities::RectMm;
use super::settings::{MarginsMm, ScaleMode};

pub const MM_PER_INCH: f64 = 25.4;
pub const PT_PER_INCH: f64 = 72.0;
pub const PT_PER_MM: f64 = PT_PER_INCH / MM_PER_INCH;

pub fn mm_to_pt(mm: f64) -> f64 {
    mm * PT_PER_MM
}

pub fn pt_to_mm(pt: f64) -> f64 {
    pt / PT_PER_MM
}

pub fn pt_to_px_checked(pt: f64, dpi: u32) -> Result<u32, &'static str> {
    if !pt.is_finite() || pt <= 0.0 || dpi == 0 {
        return Err("Dimensión física o resolución inválida.");
    }
    let px = (pt * f64::from(dpi) / PT_PER_INCH).round();
    if !px.is_finite() || px < 1.0 || px > f64::from(u32::MAX) {
        return Err("Desbordamiento al convertir puntos a píxeles.");
    }
    Ok(px as u32)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MarginsPt {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl MarginsPt {
    pub fn from_mm(m: MarginsMm) -> Self {
        let m = m.clamped();
        Self {
            top: mm_to_pt(m.top),
            right: mm_to_pt(m.right),
            bottom: mm_to_pt(m.bottom),
            left: mm_to_pt(m.left),
        }
    }
}

/// Top-left origin rectangle in PDF points (sheet space).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectPt {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectPt {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_mm(rect: RectMm) -> Self {
        Self {
            x: mm_to_pt(rect.left_mm),
            y: mm_to_pt(rect.top_mm),
            width: mm_to_pt(rect.width_mm),
            height: mm_to_pt(rect.height_mm),
        }
    }

    pub fn to_mm(self) -> RectMm {
        RectMm {
            left_mm: pt_to_mm(self.x),
            top_mm: pt_to_mm(self.y),
            width_mm: pt_to_mm(self.width),
            height_mm: pt_to_mm(self.height),
        }
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self {
            x: x0,
            y: y0,
            width: (x1 - x0).max(0.0),
            height: (y1 - y0).max(0.0),
        }
    }
}

/// Exact transformation placing one logical document page (or crop region) into a sheet slot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PagePlacementTransform {
    /// Source crop rectangle in normalized [0, 1] page coordinates, if printing a region.
    pub source_crop: Option<Bounds>,
    /// Clockwise rotation in degrees applied to the source page (0, 90, 180, 270).
    pub rotation_deg: u16,
    /// Uniform physical scale factor (`1.0` = actual size).
    pub scale: f64,
    /// Destination rectangle in sheet point coordinates where the scaled page is painted.
    pub dest_rect_pt: RectPt,
    /// Clipping rectangle in sheet point coordinates (slot boundary).
    pub clip_rect_pt: RectPt,
}

/// Computes the exact physical transform of a source page into a target slot.
pub fn compute_slot_transform(
    source_pt: (f64, f64),
    slot_rect_pt: RectPt,
    scale_mode: ScaleMode,
    auto_rotate: bool,
    center: bool,
    crop: Option<Bounds>,
) -> Result<PagePlacementTransform, &'static str> {
    if !source_pt.0.is_finite()
        || !source_pt.1.is_finite()
        || source_pt.0 <= 0.0
        || source_pt.1 <= 0.0
    {
        return Err("La página de origen tiene dimensiones físicas inválidas.");
    }
    if !slot_rect_pt.width.is_finite()
        || !slot_rect_pt.height.is_finite()
        || slot_rect_pt.width <= 0.0
        || slot_rect_pt.height <= 0.0
    {
        return Err("El área de impresión disponible es nula; reduce los márgenes.");
    }

    let (eff_w, eff_h) = if let Some(b) = crop {
        if ![b.left, b.top, b.right, b.bottom]
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            || b.right <= b.left
            || b.bottom <= b.top
        {
            return Err("La región de recorte tiene coordenadas inválidas.");
        }
        (
            source_pt.0 * f64::from(b.right - b.left),
            source_pt.1 * f64::from(b.bottom - b.top),
        )
    } else {
        source_pt
    };

    // Auto-rotate compares orientation mismatch: if rotating 90° yields a strictly
    // larger fit scale (by > 1% to avoid jitter on square pages), rotate clockwise 90°.
    let fit_0 = (slot_rect_pt.width / eff_w).min(slot_rect_pt.height / eff_h);
    let fit_90 = (slot_rect_pt.width / eff_h).min(slot_rect_pt.height / eff_w);
    let rotate_90 = auto_rotate && (fit_90 > fit_0 * 1.01);
    let (rot_w, rot_h, rotation_deg) = if rotate_90 {
        (eff_h, eff_w, 90_u16)
    } else {
        (eff_w, eff_h, 0_u16)
    };
    let fit_scale = (slot_rect_pt.width / rot_w).min(slot_rect_pt.height / rot_h);

    let scale = match scale_mode.sanitized() {
        ScaleMode::Actual => 1.0,
        ScaleMode::Fit => fit_scale,
        ScaleMode::ShrinkToFit => fit_scale.min(1.0),
        ScaleMode::CustomPercent(pct) => f64::from(pct) / 100.0,
    };
    if !scale.is_finite() || scale <= 0.0 {
        return Err("La escala calculada no es válida.");
    }

    let drawn_w = rot_w * scale;
    let drawn_h = rot_h * scale;
    let (x, y) = if center {
        (
            slot_rect_pt.x + (slot_rect_pt.width - drawn_w) * 0.5,
            slot_rect_pt.y + (slot_rect_pt.height - drawn_h) * 0.5,
        )
    } else {
        (slot_rect_pt.x, slot_rect_pt.y)
    };

    Ok(PagePlacementTransform {
        source_crop: crop,
        rotation_deg,
        scale,
        dest_rect_pt: RectPt::new(x, y, drawn_w, drawn_h),
        clip_rect_pt: slot_rect_pt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversions_preserve_iso_and_us_standards() {
        // US Letter is exactly 8.5 x 11 inches = 612 x 792 pt.
        assert!((mm_to_pt(215.9) - 612.0).abs() < 1e-6);
        assert!((mm_to_pt(279.4) - 792.0).abs() < 1e-6);
        // A4 is 210 x 297 mm ≈ 595.2756 x 841.8898 pt.
        assert!((mm_to_pt(210.0) - 595.27559).abs() < 1e-3);
        assert!((pt_to_mm(mm_to_pt(297.0)) - 297.0).abs() < 1e-9);
    }

    #[test]
    fn auto_rotate_maximizes_landscape_page_on_portrait_slot() {
        let slot = RectPt::new(18.0, 18.0, 559.0, 805.0);
        let t =
            compute_slot_transform((842.0, 595.0), slot, ScaleMode::Fit, true, true, None).unwrap();
        assert_eq!(t.rotation_deg, 90);
        assert!(
            (t.dest_rect_pt.width - slot.width).abs() < 0.5
                || (t.dest_rect_pt.height - slot.height).abs() < 0.5
        );
    }

    #[test]
    fn shrink_to_fit_never_upscales_small_pages() {
        let slot = RectPt::new(0.0, 0.0, 595.0, 842.0);
        let t = compute_slot_transform(
            (200.0, 300.0),
            slot,
            ScaleMode::ShrinkToFit,
            false,
            true,
            None,
        )
        .unwrap();
        assert!((t.scale - 1.0).abs() < 1e-9);
        assert!((t.dest_rect_pt.width - 200.0).abs() < 1e-6);
        assert!((t.dest_rect_pt.x - (595.0 - 200.0) * 0.5).abs() < 1e-6);
    }

    #[test]
    fn rejects_invalid_geometry_and_overflow_dpi() {
        let slot = RectPt::new(0.0, 0.0, 595.0, 842.0);
        assert!(
            compute_slot_transform((0.0, 100.0), slot, ScaleMode::Fit, true, true, None).is_err()
        );
        assert!(
            compute_slot_transform((100.0, f64::NAN), slot, ScaleMode::Fit, true, true, None)
                .is_err()
        );
        assert!(pt_to_px_checked(1e20, 600).is_err());
        assert!(pt_to_px_checked(100.0, 0).is_err());
    }
}
