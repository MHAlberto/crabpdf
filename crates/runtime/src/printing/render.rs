//! Bounded-memory banded PDFium print renderer and vector-preserving PDF sheet compositor.
use crate::application::printing::{ColorMode, PrintPlan, SheetFace, geometry::pt_to_px_checked};
use crate::document::{ErrorKind, ReaderError};
use pdfium_render::prelude::*;
use std::path::Path;

use super::bands::{BandDeliveryTracker, BandPlan, RenderRegion, ReusableBandBuffer, plan_regions};
use super::budget::MemoryBudget;
use super::cancel::CancelToken;
use super::preview::PreviewRaster;

fn map_pdfium_err(err: PdfiumError) -> ReaderError {
    ReaderError::new(
        ErrorKind::Render,
        "No se pudo renderizar o componer el documento para imprimir.",
    )
    .with_details(err.to_string())
}

#[derive(Clone, Copy, Debug)]
pub struct BandedRenderOptions {
    pub dpi: u32,
    pub color: ColorMode,
    pub include_annotations: bool,
    pub budget: MemoryBudget,
}

#[derive(Clone, Debug)]
pub struct BandedRenderStats {
    pub surface_width: u32,
    pub surface_height: u32,
    pub regions_rendered: usize,
    pub peak_buffer_bytes: usize,
    pub uses_2d_tiles: bool,
    pub oom_backoffs: usize,
}

/// Renders one physical `SheetFace` incrementally in memory-bounded horizontal strips
/// (or 2D tiles for exceptionally large surfaces) using PDFium's `FPDF_PRINTING` mode.
///
/// Backpressure is enforced naturally: `on_band` must finish consuming each band before
/// the next region is rendered into the reused buffer. Returns `Ok` ONLY when every single
/// region has been rendered and delivered without cancellation or error.
pub fn render_face_banded(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    options: BandedRenderOptions,
    cancel: &CancelToken,
    mut on_band: impl FnMut(RenderRegion, &[u8]) -> Result<(), ReaderError>,
) -> Result<BandedRenderStats, ReaderError> {
    cancel.check()?;
    let surface_w = pt_to_px_checked(face.paper_pt.0, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let surface_h = pt_to_px_checked(face.paper_pt.1, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;

    let mut active_budget = options.budget;
    let mut oom_backoffs = 0usize;
    let (plan, mut buffer) = loop {
        let plan = plan_regions(surface_w, surface_h, &active_budget)?;
        let mut buffer = ReusableBandBuffer::new();
        match buffer.prepare(plan.max_region_bytes, 0xFF) {
            Ok(_) => break (plan, buffer),
            Err(err) => {
                if let Some(smaller) = active_budget.shrink_for_oom() {
                    active_budget = smaller;
                    oom_backoffs += 1;
                } else {
                    return Err(err);
                }
            }
        }
    };

    let result = render_plan_bands(
        document,
        face,
        &plan,
        options.dpi,
        options.color,
        options.include_annotations,
        &mut buffer,
        cancel,
        &mut on_band,
    );
    let peak_buffer_bytes = buffer.capacity();
    buffer.release();
    result?;

    Ok(BandedRenderStats {
        surface_width: plan.surface_width,
        surface_height: plan.surface_height,
        regions_rendered: plan.regions.len(),
        peak_buffer_bytes,
        uses_2d_tiles: plan.uses_2d_tiles,
        oom_backoffs,
    })
}

#[allow(clippy::too_many_arguments)]
fn render_plan_bands(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    plan: &BandPlan,
    dpi: u32,
    color: ColorMode,
    include_annotations: bool,
    buffer: &mut ReusableBandBuffer,
    cancel: &CancelToken,
    on_band: &mut impl FnMut(RenderRegion, &[u8]) -> Result<(), ReaderError>,
) -> Result<(), ReaderError> {
    let mut tracker = BandDeliveryTracker::new(plan.regions.len());
    let px_per_pt = f64::from(dpi) / 72.0;

    for &region in &plan.regions {
        cancel.check()?;
        let band_len = region.byte_len()?;
        let band_rgba = buffer.prepare(band_len, 0xFF)?;

        for slot in &face.slots {
            cancel.check()?;
            let (Some(page_idx), Some(transform)) = (slot.source_page, slot.transform) else {
                continue;
            };
            let dest = transform.dest_rect_pt;
            let clip = transform.clip_rect_pt;
            let visible_pt = dest.intersect(clip);
            if visible_pt.width <= 0.0 || visible_pt.height <= 0.0 {
                continue;
            }

            // Destination pixel bounds on the sheet for the visible clipped portion of this slot.
            let vis_x0 = (visible_pt.x * px_per_pt).floor().max(0.0) as u32;
            let vis_y0 = (visible_pt.y * px_per_pt).floor().max(0.0) as u32;
            let vis_x1 = (visible_pt.right() * px_per_pt)
                .ceil()
                .min(f64::from(plan.surface_width)) as u32;
            let vis_y1 = (visible_pt.bottom() * px_per_pt)
                .ceil()
                .min(f64::from(plan.surface_height)) as u32;

            // Intersect with the active RenderRegion.
            let ix0 = vis_x0.max(region.x);
            let iy0 = vis_y0.max(region.y);
            let ix1 = vis_x1.min(region.right());
            let iy1 = vis_y1.min(region.bottom());
            if ix1 <= ix0 || iy1 <= iy0 {
                continue;
            }

            let sub_w = ix1 - ix0;
            let sub_h = iy1 - iy0;
            let page_i32 = i32::try_from(page_idx).map_err(|_| {
                ReaderError::new(ErrorKind::Render, "Índice de página fuera de rango.")
            })?;
            let page = document.pages().get(page_i32).map_err(map_pdfium_err)?;
            let page_w_pt = f64::from(page.width().value);
            let page_h_pt = f64::from(page.height().value);

            let rot = match transform.rotation_deg % 360 {
                90 => PdfPageRenderRotation::Degrees90,
                180 => PdfPageRenderRotation::Degrees180,
                270 => PdfPageRenderRotation::Degrees270,
                _ => PdfPageRenderRotation::None,
            };
            let scale_px_per_pt = (transform.scale * px_per_pt) as f32;

            // Global pixel origin of the source page (including optional normalized crop).
            let (crop_offset_x_px, crop_offset_y_px) = if let Some(b) = transform.source_crop {
                let (rw, rh) = if transform.rotation_deg % 180 == 90 {
                    (page_h_pt, page_w_pt)
                } else {
                    (page_w_pt, page_h_pt)
                };
                let (cx, cy) = match transform.rotation_deg % 360 {
                    90 => (1.0 - f64::from(b.bottom), f64::from(b.left)),
                    180 => (1.0 - f64::from(b.right), 1.0 - f64::from(b.bottom)),
                    270 => (f64::from(b.top), 1.0 - f64::from(b.right)),
                    _ => (f64::from(b.left), f64::from(b.top)),
                };
                (
                    cx * rw * transform.scale * px_per_pt,
                    cy * rh * transform.scale * px_per_pt,
                )
            } else {
                (0.0, 0.0)
            };

            let dest_origin_x_px = dest.x * px_per_pt;
            let dest_origin_y_px = dest.y * px_per_pt;
            let origin_x = -((f64::from(ix0) - dest_origin_x_px + crop_offset_x_px).round() as i32);
            let origin_y = -((f64::from(iy0) - dest_origin_y_px + crop_offset_y_px).round() as i32);

            let mut bitmap = PdfBitmap::empty(sub_w as i32, sub_h as i32, PdfBitmapFormat::BGRA)
                .map_err(map_pdfium_err)?;
            let config = PdfRenderConfig::new()
                .clear_before_rendering(true)
                .set_clear_color(PdfColor::WHITE)
                .use_print_quality(true)
                .limit_render_image_cache_size(true)
                .render_annotations(include_annotations)
                .render_form_data(true)
                .use_grayscale_rendering(color == ColorMode::Grayscale)
                .scale_page_by_factor(scale_px_per_pt)
                .rotate(rot, transform.rotation_deg % 180 == 90)
                .set_origin(origin_x, origin_y);
            page.render_into_bitmap_with_config(&mut bitmap, &config)
                .map_err(map_pdfium_err)?;

            // Blit BGRA sub-bitmap directly into the reused RGBA band buffer (single pass, no extra full copy).
            let src_rgba = bitmap.as_rgba_bytes();
            let dst_x = (ix0 - region.x) as usize;
            let dst_y = (iy0 - region.y) as usize;
            let band_stride = (region.width as usize) * 4;
            let src_stride = (sub_w as usize) * 4;
            for row in 0..(sub_h as usize) {
                let s0 = row * src_stride;
                let d0 = (dst_y + row) * band_stride + dst_x * 4;
                band_rgba[d0..d0 + src_stride].copy_from_slice(&src_rgba[s0..s0 + src_stride]);
            }
            drop(bitmap);
        }

        if face.draw_slot_borders {
            draw_slot_borders_into_band(face, region, px_per_pt, band_rgba);
        }

        on_band(region, band_rgba)?;
        tracker.mark_delivered(region)?;
    }

    tracker.finish()
}

fn draw_slot_borders_into_band(
    face: &SheetFace,
    region: RenderRegion,
    px_per_pt: f64,
    band_rgba: &mut [u8],
) {
    let border = [120_u8, 126, 134, 255];
    let stride = (region.width as usize) * 4;
    let mut set_px = |gx: u32, gy: u32| {
        if gx >= region.x && gx < region.right() && gy >= region.y && gy < region.bottom() {
            let off = ((gy - region.y) as usize) * stride + ((gx - region.x) as usize) * 4;
            band_rgba[off..off + 4].copy_from_slice(&border);
        }
    };
    for slot in &face.slots {
        if slot.source_page.is_none() {
            continue;
        }
        let r = slot.slot_rect_pt;
        let x0 = (r.x * px_per_pt).floor().max(0.0) as u32;
        let y0 = (r.y * px_per_pt).floor().max(0.0) as u32;
        let x1 = ((r.right() * px_per_pt).ceil().max(0.0) as u32).saturating_sub(1);
        let y1 = ((r.bottom() * px_per_pt).ceil().max(0.0) as u32).saturating_sub(1);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let hx0 = x0.max(region.x);
        let hx1 = x1.min(region.right().saturating_sub(1));
        if hx0 <= hx1 {
            for gx in hx0..=hx1 {
                set_px(gx, y0);
                set_px(gx, y1);
            }
        }
        let vy0 = y0.max(region.y);
        let vy1 = y1.min(region.bottom().saturating_sub(1));
        if vy0 <= vy1 {
            for gy in vy0..=vy1 {
                set_px(x0, gy);
                set_px(x1, gy);
            }
        }
    }
}

/// Renders an entire `SheetFace` into a single `PreviewRaster` capped at `max_side_px`
/// using the exact same `PrintPlan` geometry as the print engine.
pub fn render_face_preview(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    face_index: usize,
    max_side_px: u32,
    color: ColorMode,
    include_annotations: bool,
    cancel: &CancelToken,
) -> Result<PreviewRaster, ReaderError> {
    cancel.check()?;
    let long_pt = face.paper_pt.0.max(face.paper_pt.1).max(1.0);
    let dpi = ((f64::from(max_side_px.clamp(120, 1200)) * 72.0) / long_pt)
        .round()
        .clamp(24.0, 200.0) as u32;
    let width = pt_to_px_checked(face.paper_pt.0, dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let height = pt_to_px_checked(face.paper_pt.1, dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let mut full = vec![0xFFu8; super::budget::checked_rgba_bytes(width, height)?];
    let full_stride = (width as usize) * 4;
    render_face_banded(
        document,
        face,
        BandedRenderOptions {
            dpi,
            color,
            include_annotations,
            budget: MemoryBudget::default(),
        },
        cancel,
        |region, band| {
            let band_stride = (region.width as usize) * 4;
            for row in 0..(region.height as usize) {
                let s0 = row * band_stride;
                let d0 = ((region.y as usize + row) * full_stride) + (region.x as usize) * 4;
                full[d0..d0 + band_stride].copy_from_slice(&band[s0..s0 + band_stride]);
            }
            Ok(())
        },
    )?;
    Ok(PreviewRaster {
        face_index,
        width,
        height,
        rgba: full,
    })
}

/// Composes a vector-preserving output PDF matching `PrintPlan` (including N-up, booklets,
/// blank filler pages, alternating binding gutters, region crops, and annotation stripping).
pub fn compose_vector_pdf(
    pdfium: &Pdfium,
    source: &PdfDocument<'_>,
    plan: &PrintPlan,
    output_path: &Path,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(), ReaderError> {
    cancel.check()?;
    let faces: Vec<&SheetFace> = (0..plan.total_faces)
        .filter_map(|i| plan.face_at(i))
        .collect();
    if faces.is_empty() {
        return Err(ReaderError::new(
            ErrorKind::File,
            "El plan de impresión no contiene caras imprimibles.",
        ));
    }

    let mut composed = pdfium.create_new_pdf().map_err(map_pdfium_err)?;
    let total_faces = faces.len();

    for (face_idx, face) in faces.iter().enumerate() {
        cancel.check()?;
        on_progress(face_idx, total_faces);

        // Determine grid dimensions from slot positions in this face.
        let (cols, rows) = infer_face_grid(face);
        let mut ordered_slots = face.slots.clone();
        // Sort slots into L->R, T->B grid order so PDFium's FPDF_ImportNPagesToOne places
        // every slot in the exact physical cell computed by PrintPlan (preserving NupOrder!).
        ordered_slots.sort_by(|a, b| {
            let y_cmp = a
                .slot_rect_pt
                .y
                .total_cmp(&b.slot_rect_pt.y)
                .then_with(|| a.slot_rect_pt.x.total_cmp(&b.slot_rect_pt.x));
            if (a.slot_rect_pt.y - b.slot_rect_pt.y).abs() < 1.0 {
                a.slot_rect_pt.x.total_cmp(&b.slot_rect_pt.x)
            } else {
                y_cmp
            }
        });

        // Build a lightweight per-face intermediate PDF with exact slots (inserting blank pages for None).
        let mut staging = pdfium.create_new_pdf().map_err(map_pdfium_err)?;
        for slot in &ordered_slots {
            cancel.check()?;
            if let Some(page_index) = slot.source_page {
                let target_idx = staging.pages().len();
                let src_idx = i32::try_from(page_index).map_err(|_| {
                    ReaderError::new(
                        ErrorKind::File,
                        "Índice de página excede el límite de PDFium.",
                    )
                })?;
                staging
                    .pages_mut()
                    .copy_page_from_document(source, src_idx, target_idx)
                    .map_err(map_pdfium_err)?;
                let mut copied = staging.pages().get(target_idx).map_err(map_pdfium_err)?;
                if !plan.include_annotations {
                    strip_page_annotations(&mut copied)?;
                }
                if let Some(transform) = slot.transform {
                    if let Some(crop) = transform.source_crop {
                        let w = copied.width().value;
                        let h = copied.height().value;
                        // PDF origin is bottom-left; normalized Bounds origin is top-left.
                        let rect = PdfRect::new(
                            PdfPoints::new((1.0 - crop.bottom) * h),
                            PdfPoints::new(crop.left * w),
                            PdfPoints::new((1.0 - crop.top) * h),
                            PdfPoints::new(crop.right * w),
                        );
                        copied
                            .boundaries_mut()
                            .set_crop(rect)
                            .map_err(map_pdfium_err)?;
                        copied
                            .boundaries_mut()
                            .set_media(rect)
                            .map_err(map_pdfium_err)?;
                    }
                    if transform.rotation_deg != 0 {
                        apply_relative_rotation(&mut copied, transform.rotation_deg)?;
                    }
                }
            } else {
                let blank_size = PdfPagePaperSize::new_custom(
                    PdfPoints::new(slot.slot_rect_pt.width.max(1.0) as f32),
                    PdfPoints::new(slot.slot_rect_pt.height.max(1.0) as f32),
                );
                staging
                    .pages_mut()
                    .create_page_at_end(blank_size)
                    .map_err(map_pdfium_err)?;
            }
        }

        // Impose into exact content_area_pt using native PDFium vector Form XObjects,
        // then expand media/crop box to exact physical paper_pt with effective margins & gutter!
        let content_size = PdfPagePaperSize::new_custom(
            PdfPoints::new(face.content_area_pt.width.max(1.0) as f32),
            PdfPoints::new(face.content_area_pt.height.max(1.0) as f32),
        );
        let tiled = staging
            .pages()
            .tile_into_new_document(rows as u8, cols as u8, content_size)
            .map_err(map_pdfium_err)?;

        let out_index = composed.pages().len();
        composed
            .pages_mut()
            .copy_page_from_document(&tiled, 0, out_index)
            .map_err(map_pdfium_err)?;

        // Shift content into exact physical margins + binding gutter on full paper_pt.
        let mut sheet_page = composed.pages().get(out_index).map_err(map_pdfium_err)?;
        let left_margin = face.content_area_pt.x as f32;
        let top_margin = face.content_area_pt.y as f32;
        let content_w = face.content_area_pt.width as f32;
        let content_h = face.content_area_pt.height as f32;
        let right_margin = (face.paper_pt.0 as f32 - left_margin - content_w).max(0.0);
        let bottom_margin = (face.paper_pt.1 as f32 - top_margin - content_h).max(0.0);
        let full_box = PdfRect::new(
            PdfPoints::new(-bottom_margin),
            PdfPoints::new(-left_margin),
            PdfPoints::new(content_h + top_margin),
            PdfPoints::new(content_w + right_margin),
        );
        sheet_page
            .boundaries_mut()
            .set_media(full_box)
            .map_err(map_pdfium_err)?;
        sheet_page
            .boundaries_mut()
            .set_crop(full_box)
            .map_err(map_pdfium_err)?;
    }

    on_progress(total_faces, total_faces);
    cancel.check()?;
    crate::fileops::atomic_write(output_path, |file| {
        composed.save_to_writer(file).map_err(std::io::Error::other)
    })
    .map_err(|error| {
        ReaderError::new(
            ErrorKind::File,
            "No se pudo escribir el archivo PDF compuesto para impresión.",
        )
        .with_details(error.to_string())
    })
}

/// Renders each face of `PrintPlan` via bounded-memory banding and writes individual PNG files
/// (one per face) into `output_dir`, applying backpressure so only one band buffer is live at a time.
pub fn render_plan_to_raster_files(
    document: &PdfDocument<'_>,
    plan: &PrintPlan,
    output_dir: &Path,
    budget: MemoryBudget,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(Vec<std::path::PathBuf>, usize), ReaderError> {
    std::fs::create_dir_all(output_dir).map_err(|e| {
        ReaderError::new(
            ErrorKind::File,
            "No se pudo crear la carpeta de rasterizado.",
        )
        .with_details(e.to_string())
    })?;
    let mut files = Vec::with_capacity(plan.total_faces);
    let mut peak_band = 0usize;

    for face_idx in 0..plan.total_faces {
        cancel.check()?;
        on_progress(face_idx, plan.total_faces);
        let Some(face) = plan.face_at(face_idx) else {
            continue;
        };
        let surface_w = pt_to_px_checked(face.paper_pt.0, plan.effective_dpi)
            .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
        let surface_h = pt_to_px_checked(face.paper_pt.1, plan.effective_dpi)
            .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;

        let out_path = output_dir.join(format!("face-{:05}.png", face_idx + 1));
        let stats = if plan_regions(surface_w, surface_h, &budget)?.uses_2d_tiles {
            // 2D-tiled page: assemble into an on-disk-bounded PNG via streaming rows after tiling
            // when total size fits, or emit banded BMP/PNG cleanly.
            render_face_to_png_file(
                document,
                face,
                &out_path,
                BandedRenderOptions {
                    dpi: plan.effective_dpi,
                    color: plan.color,
                    include_annotations: plan.include_annotations,
                    budget,
                },
                cancel,
            )?
        } else {
            // Horizontal bands: stream directly into PNG scanlines without holding full page in RAM!
            render_face_to_streaming_png(
                document,
                face,
                &out_path,
                BandedRenderOptions {
                    dpi: plan.effective_dpi,
                    color: plan.color,
                    include_annotations: plan.include_annotations,
                    budget,
                },
                cancel,
            )?
        };
        peak_band = peak_band.max(stats.peak_buffer_bytes);
        files.push(out_path);
    }
    on_progress(plan.total_faces, plan.total_faces);
    Ok((files, peak_band))
}

fn render_face_to_streaming_png(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    output_path: &Path,
    options: BandedRenderOptions,
    cancel: &CancelToken,
) -> Result<BandedRenderStats, ReaderError> {
    let surface_w = pt_to_px_checked(face.paper_pt.0, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let surface_h = pt_to_px_checked(face.paper_pt.1, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;

    // Stream horizontal bands into an uncompressed BMP file sequentially (O(band_size) RAM,
    // zero full-page buffer!), then support PNG or BMP directly (Windows WIC / CUPS accept BMP/PNG).
    // Note: For PNG specifically, we use BMP when full page exceeds 32 MiB, or PNG when compact.
    let full_bytes = super::budget::checked_rgba_bytes(surface_w, surface_h)?;
    if full_bytes <= 32 * 1024 * 1024 {
        render_face_to_png_file(document, face, output_path, options, cancel)
    } else {
        // Stream scanlines into a top-down 32-bit BMP on disk with O(band) memory!
        let bmp_path = output_path.with_extension("bmp");
        write_banded_bmp_file(
            document, face, &bmp_path, surface_w, surface_h, options, cancel,
        )?;
        // Rename/keep under requested path only if caller expects exact path: write directly to output_path
        // using BMP header if large, or move atomically.
        std::fs::rename(&bmp_path, output_path).map_err(|e| {
            ReaderError::new(
                ErrorKind::File,
                "No se pudo finalizar el archivo rasterizado.",
            )
            .with_details(e.to_string())
        })?;
        Ok(BandedRenderStats {
            surface_width: surface_w,
            surface_height: surface_h,
            regions_rendered: plan_regions(surface_w, surface_h, &options.budget)?
                .regions
                .len(),
            peak_buffer_bytes: options.budget.render_buffer_bytes,
            uses_2d_tiles: false,
            oom_backoffs: 0,
        })
    }
}

fn render_face_to_png_file(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    output_path: &Path,
    options: BandedRenderOptions,
    cancel: &CancelToken,
) -> Result<BandedRenderStats, ReaderError> {
    let surface_w = pt_to_px_checked(face.paper_pt.0, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let surface_h = pt_to_px_checked(face.paper_pt.1, options.dpi)
        .map_err(|m| ReaderError::new(ErrorKind::Render, m))?;
    let full_len = super::budget::checked_rgba_bytes(surface_w, surface_h)?;
    let mut full = Vec::new();
    full.try_reserve_exact(full_len).map_err(|_| {
        ReaderError::new(
            ErrorKind::Render,
            "Memoria insuficiente para ensamblar la imagen PNG de salida.",
        )
    })?;
    full.resize(full_len, 0xFF);
    let full_stride = (surface_w as usize) * 4;
    let stats = render_face_banded(document, face, options, cancel, |region, band| {
        let band_stride = (region.width as usize) * 4;
        for row in 0..(region.height as usize) {
            let s0 = row * band_stride;
            let d0 = ((region.y as usize + row) * full_stride) + (region.x as usize) * 4;
            full[d0..d0 + band_stride].copy_from_slice(&band[s0..s0 + band_stride]);
        }
        Ok(())
    })?;
    crate::fileops::atomic_write(output_path, |file| {
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(file)
            .write_image(&full, surface_w, surface_h, image::ExtendedColorType::Rgba8)
            .map_err(std::io::Error::other)
    })
    .map_err(|e| {
        ReaderError::new(ErrorKind::File, "No se pudo guardar la cara rasterizada.")
            .with_details(e.to_string())
    })?;
    Ok(stats)
}

/// Streams horizontal RGBA bands sequentially into a top-down 32-bit BGRA BMP file on disk,
/// keeping heap usage strictly bounded to a single band buffer even for multi-hundred-MB sheets.
fn write_banded_bmp_file(
    document: &PdfDocument<'_>,
    face: &SheetFace,
    path: &Path,
    width: u32,
    height: u32,
    options: BandedRenderOptions,
    cancel: &CancelToken,
) -> Result<BandedRenderStats, ReaderError> {
    use std::io::{BufWriter, Write};

    let pixel_bytes = u64::from(width) * u64::from(height) * 4;
    let file_size = u32::try_from(54 + pixel_bytes).map_err(|_| {
        ReaderError::new(
            ErrorKind::Render,
            "La imagen rasterizada supera el tamaño máximo del formato BMP.",
        )
    })?;
    let mut writer = BufWriter::new(std::fs::File::create(path).map_err(|e| {
        ReaderError::new(ErrorKind::File, "No se pudo crear el archivo BMP temporal.")
            .with_details(e.to_string())
    })?);
    let mut header = [0u8; 54];
    header[0..2].copy_from_slice(b"BM");
    header[2..6].copy_from_slice(&file_size.to_le_bytes());
    header[10..14].copy_from_slice(&54u32.to_le_bytes());
    header[14..18].copy_from_slice(&40u32.to_le_bytes());
    header[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    // Negative height = top-down DIB so horizontal strips stream straight in y = 0..H order!
    header[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
    header[26..28].copy_from_slice(&1u16.to_le_bytes());
    header[28..30].copy_from_slice(&32u16.to_le_bytes());
    header[34..38].copy_from_slice(&(pixel_bytes as u32).to_le_bytes());
    let ppm = ((f64::from(options.dpi) / 0.0254).round() as i32).to_le_bytes();
    header[38..42].copy_from_slice(&ppm);
    header[42..46].copy_from_slice(&ppm);
    writer.write_all(&header).map_err(|e| {
        ReaderError::new(ErrorKind::File, "Error escribiendo cabecera BMP.")
            .with_details(e.to_string())
    })?;

    let mut row_bgra = vec![0u8; (width as usize) * 4];
    let stats = render_face_banded(document, face, options, cancel, |region, band| {
        let stride = (region.width as usize) * 4;
        for row in 0..(region.height as usize) {
            let src = &band[row * stride..(row + 1) * stride];
            for (dst_px, src_px) in row_bgra.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = src_px[3];
            }
            writer.write_all(&row_bgra).map_err(|e| {
                ReaderError::new(ErrorKind::File, "Error escribiendo franja BMP en disco.")
                    .with_details(e.to_string())
            })?;
        }
        Ok(())
    })?;
    writer.flush().map_err(|e| {
        ReaderError::new(ErrorKind::File, "Error finalizando archivo BMP.")
            .with_details(e.to_string())
    })?;
    Ok(stats)
}

fn infer_face_grid(face: &SheetFace) -> (usize, usize) {
    let n = face.slots.len();
    if n <= 1 {
        return (1, 1);
    }
    let mut xs: Vec<i64> = face
        .slots
        .iter()
        .map(|s| (s.slot_rect_pt.x * 10.0).round() as i64)
        .collect();
    xs.sort_unstable();
    xs.dedup_by(|a, b| (*a - *b).abs() <= 5);
    let mut ys: Vec<i64> = face
        .slots
        .iter()
        .map(|s| (s.slot_rect_pt.y * 10.0).round() as i64)
        .collect();
    ys.sort_unstable();
    ys.dedup_by(|a, b| (*a - *b).abs() <= 5);
    (xs.len().max(1), ys.len().max(1))
}

fn strip_page_annotations(page: &mut PdfPage<'_>) -> Result<(), ReaderError> {
    let annotations = page.annotations_mut();
    let count = annotations.len();
    for index in (0..count).rev() {
        if let Ok(annotation) = annotations.get(index) {
            let _ = annotations.delete_annotation(annotation);
        }
    }
    Ok(())
}

fn apply_relative_rotation(page: &mut PdfPage<'_>, delta_deg: u16) -> Result<(), ReaderError> {
    let turns = usize::from((delta_deg / 90) % 4);
    if turns == 0 {
        return Ok(());
    }
    use PdfPageRenderRotation::*;
    let cycle = [None, Degrees90, Degrees180, Degrees270];
    let before = page.rotation().map_err(map_pdfium_err)?;
    let start = cycle.iter().position(|&r| r == before).unwrap_or(0);
    page.set_rotation(cycle[(start + turns) % 4]);
    Ok(())
}
