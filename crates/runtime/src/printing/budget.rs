//! Platform memory budgets, overflow-checked pixel math, and OOM region backoff policy.
use crate::document::{ErrorKind, ReaderError};

/// 6 MiB default band buffer on 32-bit targets (within the 4–8 MiB x86 budget).
pub const DEFAULT_RENDER_BUFFER_X86: usize = 6 * 1024 * 1024;
/// 16 MiB default band buffer on 64-bit targets (Windows x64, Linux x64, macOS).
pub const DEFAULT_RENDER_BUFFER_X64: usize = 16 * 1024 * 1024;
/// 32 MiB default LRU byte budget for print preview surfaces.
pub const DEFAULT_PREVIEW_CACHE_BYTES: usize = 32 * 1024 * 1024;
/// Minimum band buffer floor during recoverable OOM region-shrink backoff.
pub const MIN_RENDER_BUFFER_BYTES: usize = 256 * 1024;
/// Maximum single side in pixels (covers A0 at 300 DPI ≈ 9,933 × 14,043 px via 2D tiling).
pub const DEFAULT_MAX_SURFACE_SIDE_PX: u32 = 16_384;
/// Maximum total pixels per physical sheet face (covers A0 @ 300 DPI ≈ 139.5M px).
pub const DEFAULT_MAX_SURFACE_PIXELS: u64 = 256_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBudget {
    /// Maximum byte size of the reusable output raster buffer (NOT process RSS).
    pub render_buffer_bytes: usize,
    /// Maximum LRU byte budget for cached print preview sheets.
    pub preview_cache_bytes: usize,
    /// Hard guard against pathological page side lengths.
    pub max_surface_side_px: u32,
    /// Hard guard against pathological surface pixel counts.
    pub max_surface_pixels: u64,
}

impl Default for MemoryBudget {
    fn default() -> Self {
        Self::for_current_platform()
    }
}

impl MemoryBudget {
    pub const fn for_current_platform() -> Self {
        let render_buffer_bytes = if cfg!(target_pointer_width = "32") {
            DEFAULT_RENDER_BUFFER_X86
        } else {
            DEFAULT_RENDER_BUFFER_X64
        };
        Self {
            render_buffer_bytes,
            preview_cache_bytes: DEFAULT_PREVIEW_CACHE_BYTES,
            max_surface_side_px: DEFAULT_MAX_SURFACE_SIDE_PX,
            max_surface_pixels: DEFAULT_MAX_SURFACE_PIXELS,
        }
    }

    pub const fn with_render_buffer_bytes(mut self, bytes: usize) -> Self {
        self.render_buffer_bytes = if bytes < MIN_RENDER_BUFFER_BYTES {
            MIN_RENDER_BUFFER_BYTES
        } else {
            bytes
        };
        self
    }

    /// Halves the band buffer budget upon recoverable allocation failure before any DPI reduction.
    pub fn shrink_for_oom(self) -> Option<Self> {
        if self.render_buffer_bytes <= MIN_RENDER_BUFFER_BYTES {
            return None;
        }
        let next = (self.render_buffer_bytes / 2).max(MIN_RENDER_BUFFER_BYTES);
        if next >= self.render_buffer_bytes {
            return None;
        }
        Some(Self {
            render_buffer_bytes: next,
            ..self
        })
    }

    pub fn validate_surface(&self, width: u32, height: u32) -> Result<u64, ReaderError> {
        if width == 0 || height == 0 {
            return Err(ReaderError::new(
                ErrorKind::Render,
                "La superficie de impresión tiene dimensiones vacías.",
            ));
        }
        if width > self.max_surface_side_px || height > self.max_surface_side_px {
            return Err(ReaderError::new(
                ErrorKind::Render,
                format!(
                    "La página solicitada ({width} × {height} px) supera el límite máximo por lado ({} px).",
                    self.max_surface_side_px
                ),
            ));
        }
        let pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| {
                ReaderError::new(
                    ErrorKind::Render,
                    "Desbordamiento aritmético al calcular el tamaño de la superficie.",
                )
            })?;
        if pixels > self.max_surface_pixels {
            return Err(ReaderError::new(
                ErrorKind::Render,
                format!(
                    "La página solicitada ({width} × {height} px) excede el límite seguro de píxeles."
                ),
            ));
        }
        Ok(pixels)
    }
}

/// Computes `width * height * 4` using checked arithmetic so pathological dimensions never wrap.
pub fn checked_rgba_bytes(width: u32, height: u32) -> Result<usize, ReaderError> {
    let w = usize::try_from(width).map_err(|_| overflow_error())?;
    let h = usize::try_from(height).map_err(|_| overflow_error())?;
    w.checked_mul(h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(overflow_error)
}

fn overflow_error() -> ReaderError {
    ReaderError::new(
        ErrorKind::Render,
        "Desbordamiento aritmético al reservar el buffer de impresión.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_defaults_match_platform_targets_and_oom_shrink_steps_down_cleanly() {
        let budget = MemoryBudget::for_current_platform();
        if cfg!(target_pointer_width = "32") {
            assert!((4 * 1024 * 1024..=8 * 1024 * 1024).contains(&budget.render_buffer_bytes));
        } else {
            assert_eq!(budget.render_buffer_bytes, 16 * 1024 * 1024);
        }
        assert_eq!(budget.preview_cache_bytes, 32 * 1024 * 1024);

        let mut cur = budget;
        let mut steps = 0;
        while let Some(smaller) = cur.shrink_for_oom() {
            assert!(smaller.render_buffer_bytes < cur.render_buffer_bytes);
            assert!(smaller.render_buffer_bytes >= MIN_RENDER_BUFFER_BYTES);
            cur = smaller;
            steps += 1;
        }
        assert!(steps >= 4);
        assert_eq!(cur.render_buffer_bytes, MIN_RENDER_BUFFER_BYTES);
    }

    #[test]
    fn checked_rgba_bytes_rejects_overflow_and_pathological_dimensions() {
        assert!(checked_rgba_bytes(u32::MAX, u32::MAX).is_err());
        let budget = MemoryBudget::default();
        assert!(budget.validate_surface(0, 100).is_err());
        assert!(budget.validate_surface(100, 0).is_err());
        assert!(budget.validate_surface(30_000, 30_000).is_err());
        // A0 at 300 DPI (~9933 x 14043) must be accepted for 2D tiling!
        assert!(budget.validate_surface(9_933, 14_043).is_ok());
    }
}
