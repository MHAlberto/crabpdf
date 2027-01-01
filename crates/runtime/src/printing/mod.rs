//! CrabPDF Print Engine runtime: bounded-memory banded rendering, vector composition,
//! consistent snapshots, cooperative cancellation, and 32 MiB LRU preview cache.

pub mod bands;
pub mod budget;
pub mod cancel;
pub mod preview;
pub mod render;
pub mod snapshot;

pub use bands::{BandDeliveryTracker, BandPlan, RenderRegion, ReusableBandBuffer, plan_regions};
pub use budget::{
    DEFAULT_PREVIEW_CACHE_BYTES, DEFAULT_RENDER_BUFFER_X64, DEFAULT_RENDER_BUFFER_X86,
    MIN_RENDER_BUFFER_BYTES, MemoryBudget, checked_rgba_bytes,
};
pub use cancel::{CancelToken, PreviewGeneration};
pub use preview::{PreviewCache, PreviewKey, PreviewRaster, prioritized_preview_faces};
pub use render::{
    BandedRenderOptions, BandedRenderStats, compose_vector_pdf, render_face_banded,
    render_face_preview, render_plan_to_raster_files,
};
pub use snapshot::{PrintSnapshot, cleanup_stale_print_dirs};
