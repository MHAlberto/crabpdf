//! Pure CrabPDF Print Engine domain model: settings, real printer capabilities,
//! ranges, physical geometry, sheet imposition, and single-source-of-truth PrintPlan.
//! No I/O, threads, GUI, or native handles are permitted in this crate.

pub mod capabilities;
pub mod geometry;
pub mod imposition;
pub mod plan;
pub mod ranges;
pub mod settings;

pub use capabilities::{
    CapabilitySupport, InputFormat, MediaSize, PaperTray, PrinterCapabilities, PrinterStatus,
    RectMm, ResolutionDpi,
};
pub use geometry::{
    MM_PER_INCH, MarginsPt, PT_PER_INCH, PT_PER_MM, PagePlacementTransform, RectPt,
};
pub use imposition::{PhysicalSheet, SheetFace, SheetFaceSide, SlotAssignment};
pub use plan::{DocumentPrintSource, DriverDelegation, ExecutionBackend, PrintJobState, PrintPlan};
pub use ranges::{MAX_PRINT_PAGES, format_page_summary, pages, resolve_pages};
pub use settings::{
    BackendPolicy, BindingGutterMm, BookletBinding, BookletSubset, ColorMode, DuplexMode,
    GutterEdge, ImpositionMode, MarginsMm, MarginsPreset, NupLayout, NupOrder, Orientation,
    PageSelection, PageSubset, PrintSettings, PrinterProfile, ScaleMode, parse_cli_print_settings,
};
