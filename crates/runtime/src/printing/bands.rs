//! Horizontal band and 2D tile partitioning with reusable buffers and strict delivery tracking.
use crate::document::{ErrorKind, ReaderError};

use super::budget::{MemoryBudget, checked_rgba_bytes};

/// Minimum strip height in pixels before switching automatically to 2D tiles.
const MIN_HORIZONTAL_BAND_HEIGHT: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub index: usize,
    pub total: usize,
}

impl RenderRegion {
    pub fn right(self) -> u32 {
        self.x + self.width
    }

    pub fn bottom(self) -> u32 {
        self.y + self.height
    }

    pub fn byte_len(self) -> Result<usize, ReaderError> {
        checked_rgba_bytes(self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BandPlan {
    pub surface_width: u32,
    pub surface_height: u32,
    pub regions: Vec<RenderRegion>,
    pub max_region_bytes: usize,
    pub uses_2d_tiles: bool,
}

/// Partitions a sheet surface into horizontal strips (preferred: zero vertical seams) or
/// 2D tiles when a full-width strip of 16 rows would exceed `budget.render_buffer_bytes`.
pub fn plan_regions(
    surface_width: u32,
    surface_height: u32,
    budget: &MemoryBudget,
) -> Result<BandPlan, ReaderError> {
    budget.validate_surface(surface_width, surface_height)?;
    let row_bytes = checked_rgba_bytes(surface_width, 1)?;
    let min_strip_bytes = row_bytes.saturating_mul(MIN_HORIZONTAL_BAND_HEIGHT as usize);

    let mut raw_rects: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut max_region_bytes = 0usize;
    let uses_2d_tiles;

    if min_strip_bytes <= budget.render_buffer_bytes {
        // Horizontal 1D banding across full sheet width.
        uses_2d_tiles = false;
        let max_rows = (budget.render_buffer_bytes / row_bytes)
            .clamp(MIN_HORIZONTAL_BAND_HEIGHT as usize, surface_height as usize)
            as u32;
        let mut y = 0u32;
        while y < surface_height {
            let h = max_rows.min(surface_height - y);
            let bytes = checked_rgba_bytes(surface_width, h)?;
            max_region_bytes = max_region_bytes.max(bytes);
            raw_rects.push((0, y, surface_width, h));
            y += h;
        }
    } else {
        // Exceptionally wide surface (e.g. A0 at high DPI or tight OOM backoff): use 2D tiles.
        uses_2d_tiles = true;
        let max_pixels = (budget.render_buffer_bytes / 4).max(64 * 64);
        let tile_side = ((max_pixels as f64).sqrt().floor() as u32)
            .clamp(64, 4096)
            .min(surface_width.max(surface_height));
        // Align down to a multiple of 16 px while guaranteeing tile_w * tile_h * 4 <= budget.
        let tile_w = ((tile_side / 16) * 16).max(64).min(surface_width);
        let max_tile_h =
            ((budget.render_buffer_bytes / (tile_w as usize * 4)) as u32).clamp(16, surface_height);
        let tile_h = if max_tile_h >= 64 {
            (max_tile_h / 16) * 16
        } else {
            max_tile_h
        }
        .max(1)
        .min(surface_height);

        let mut y = 0u32;
        while y < surface_height {
            let h = tile_h.min(surface_height - y);
            let mut x = 0u32;
            while x < surface_width {
                let w = tile_w.min(surface_width - x);
                let bytes = checked_rgba_bytes(w, h)?;
                max_region_bytes = max_region_bytes.max(bytes);
                raw_rects.push((x, y, w, h));
                x += w;
            }
            y += h;
        }
    }

    let total = raw_rects.len();
    let regions = raw_rects
        .into_iter()
        .enumerate()
        .map(|(index, (x, y, width, height))| RenderRegion {
            x,
            y,
            width,
            height,
            index,
            total,
        })
        .collect();

    Ok(BandPlan {
        surface_width,
        surface_height,
        regions,
        max_region_bytes,
        uses_2d_tiles,
    })
}

/// Reusable RGBA pixel buffer with fallible allocation and bounded capacity.
#[derive(Default)]
pub struct ReusableBandBuffer {
    bytes: Vec<u8>,
}

impl ReusableBandBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ensures the buffer can hold `len` bytes using fallible reservation (`try_reserve_exact`),
    /// fills with `fill_byte`, and returns a mutable slice.
    pub fn prepare(&mut self, len: usize, fill_byte: u8) -> Result<&mut [u8], ReaderError> {
        if self.bytes.capacity() < len {
            self.bytes.clear();
            self.bytes.shrink_to(0);
            self.bytes.try_reserve_exact(len).map_err(|_| {
                ReaderError::new(
                    ErrorKind::Render,
                    format!("No se pudo asignar el buffer de franja de {len} bytes."),
                )
            })?;
        }
        self.bytes.resize(len, fill_byte);
        self.bytes[..len].fill(fill_byte);
        Ok(&mut self.bytes[..len])
    }

    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    /// Releases allocated heap memory immediately after finishing a page or job.
    pub fn release(&mut self) {
        self.bytes.clear();
        self.bytes.shrink_to_fit();
    }
}

/// Enforces that a page is never reported complete until every single region has been delivered.
#[derive(Debug)]
pub struct BandDeliveryTracker {
    expected: usize,
    delivered: usize,
}

impl BandDeliveryTracker {
    pub fn new(expected: usize) -> Self {
        Self {
            expected,
            delivered: 0,
        }
    }

    pub fn mark_delivered(&mut self, region: RenderRegion) -> Result<(), ReaderError> {
        if region.index != self.delivered || region.total != self.expected {
            return Err(ReaderError::new(
                ErrorKind::Render,
                "Secuencia inconsistente de franjas durante el renderizado de impresión.",
            ));
        }
        self.delivered += 1;
        Ok(())
    }

    pub fn finish(self) -> Result<(), ReaderError> {
        if self.expected == 0 || self.delivered != self.expected {
            return Err(ReaderError::new(
                ErrorKind::Render,
                format!(
                    "Renderizado incompleto: solo se entregaron {} de {} regiones.",
                    self.delivered, self.expected
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_exact_partition(plan: &BandPlan) {
        let mut total_area = 0u64;
        for (i, a) in plan.regions.iter().enumerate() {
            assert_eq!(a.index, i);
            assert_eq!(a.total, plan.regions.len());
            assert!(a.width > 0 && a.height > 0);
            assert!(a.right() <= plan.surface_width);
            assert!(a.bottom() <= plan.surface_height);
            total_area += u64::from(a.width) * u64::from(a.height);
            for b in &plan.regions[i + 1..] {
                let overlap_x = a.x < b.right() && b.x < a.right();
                let overlap_y = a.y < b.bottom() && b.y < a.bottom();
                assert!(
                    !(overlap_x && overlap_y),
                    "overlapping regions: {a:?} vs {b:?}"
                );
            }
        }
        assert_eq!(
            total_area,
            u64::from(plan.surface_width) * u64::from(plan.surface_height),
            "regions must cover 100% of surface with zero gaps"
        );
    }

    #[test]
    fn a4_at_600_dpi_respects_16mib_and_6mib_budgets_with_horizontal_bands() {
        // A4 at 600 DPI ≈ 4961 x 7016 px (full page ≈ 139 MiB RGBA).
        for limit in [6 * 1024 * 1024, 16 * 1024 * 1024] {
            let budget = MemoryBudget::default().with_render_buffer_bytes(limit);
            let plan = plan_regions(4_961, 7_016, &budget).unwrap();
            assert!(!plan.uses_2d_tiles);
            assert!(plan.regions.len() > 1);
            assert!(plan.max_region_bytes <= limit);
            assert_exact_partition(&plan);
        }
    }

    #[test]
    fn a0_at_300_dpi_under_tight_budget_switches_to_2d_tiles() {
        // A0 at 300 DPI = 9933 x 14043 px; row = ~39.7 KiB; 16 rows = ~635 KiB.
        // With 256 KiB OOM-backoff budget, 16 full-width rows don't fit -> 2D tiling activates.
        let tight = MemoryBudget::default().with_render_buffer_bytes(256 * 1024);
        let plan = plan_regions(9_933, 14_043, &tight).unwrap();
        assert!(plan.uses_2d_tiles);
        assert!(plan.max_region_bytes <= 256 * 1024);
        assert_exact_partition(&plan);
    }

    #[test]
    fn delivery_tracker_rejects_partial_or_out_of_order_completion() {
        let mut tracker = BandDeliveryTracker::new(3);
        tracker
            .mark_delivered(RenderRegion {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
                index: 0,
                total: 3,
            })
            .unwrap();
        assert!(tracker.finish().is_err());

        let mut ok_tracker = BandDeliveryTracker::new(2);
        for idx in 0..2 {
            ok_tracker
                .mark_delivered(RenderRegion {
                    x: 0,
                    y: idx as u32 * 10,
                    width: 10,
                    height: 10,
                    index: idx,
                    total: 2,
                })
                .unwrap();
        }
        assert!(ok_tracker.finish().is_ok());
    }

    #[test]
    fn reusable_buffer_does_not_reallocate_for_smaller_trailing_bands() {
        let mut buf = ReusableBandBuffer::new();
        buf.prepare(1024 * 64, 0xFF).unwrap();
        let cap = buf.capacity();
        buf.prepare(1024 * 16, 0xFF).unwrap();
        assert_eq!(buf.capacity(), cap);
        buf.release();
        assert_eq!(buf.capacity(), 0);
    }
}
