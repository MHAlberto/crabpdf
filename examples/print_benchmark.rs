//! Reproducible CrabPDF 0.9.4 Print Engine benchmark suite.
//!
//! Run with native PDFium installed:
//!   $env:RUST_READER_PDFIUM = (Resolve-Path 'native/pdfium.dll').Path
//!   cargo run --release --locked --offline --example print_benchmark
//!
//! All printer queries are strictly read-only; no physical printer job is ever submitted.

use crabpdf::desktop::printing::{discover_printers, query_capabilities};
use crabpdf::engine::{PdfiumEngine, bind_pdfium};
use crabpdf_application::printing::{
    BookletBinding, BookletSubset, CapabilitySupport, ColorMode, DocumentPrintSource, DuplexMode,
    ImpositionMode, InputFormat, NupLayout, NupOrder, PageSelection, PrintPlan, PrintSettings,
    PrinterCapabilities, ScaleMode,
};
use crabpdf_core::document::PageSize;
use crabpdf_runtime::printing::{
    BandedRenderOptions, CancelToken, DEFAULT_RENDER_BUFFER_X64, DEFAULT_RENDER_BUFFER_X86,
    MemoryBudget, PreviewCache, PreviewKey, compose_vector_pdf, render_face_banded,
    render_face_preview, render_plan_to_raster_files,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Instant,
};

fn generate_pdf(path: &Path, page_count: usize) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = Vec::with_capacity(page_count.saturating_mul(240) + 2048);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize];
    let mut add_obj = |body: &[u8]| -> usize {
        let id = offsets.len();
        offsets.push(out.len());
        let _ = writeln!(out, "{id} 0 obj");
        out.extend_from_slice(body);
        if !body.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend_from_slice(b"endobj\n");
        id
    };

    let font_obj = add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let pages_tree_id = 1 + 1 + page_count * 2;
    let mut kids = Vec::with_capacity(page_count);
    for n in 1..=page_count {
        let stream = format!(
            "q 0.15 0.28 0.55 RG 0.8 w 40 40 515 761 re S 0.8 0.2 0.1 RG 50 70 m 545 770 l S \
             0 0 0 rg BT /F1 13 Tf 56 760 Td (CrabPDF 0.9.4 Benchmark - Page {n} of {page_count}) Tj \
             0 -22 Td /F1 9 Tf (Theorem: sum_{{k=1}}^n k = n(n+1)/2, vector math & crisp small font) Tj ET Q\n"
        );
        let content_body = format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len());
        let content_id = add_obj(content_body.as_bytes());
        let page_dict = format!(
            "<< /Type /Page /Parent {pages_tree_id} 0 R /MediaBox [0 0 595.28 841.89] \
             /Resources << /Font << /F1 {font_obj} 0 R >> >> /Contents {content_id} 0 R >>"
        );
        kids.push(add_obj(page_dict.as_bytes()));
    }
    let kids_str: String = kids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    let actual_pages = add_obj(
        format!(
            "<< /Type /Pages /Count {} /Kids [{kids_str}] >>",
            kids.len()
        )
        .as_bytes(),
    );
    assert_eq!(actual_pages, pages_tree_id);
    let catalog = add_obj(format!("<< /Type /Catalog /Pages {actual_pages} 0 R >>").as_bytes());
    let xref = out.len();
    let _ = writeln!(out, "xref\n0 {}", offsets.len());
    let _ = writeln!(out, "0000000000 65535 f ");
    for &off in &offsets[1..] {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        out,
        "trailer\n<< /Size {} /Root {catalog} 0 R >>\nstartxref\n{xref}\n%%EOF",
        offsets.len()
    );
    fs::write(path, out)
}

fn duplex_pdf_caps() -> PrinterCapabilities {
    let mut caps = PrinterCapabilities::unknown("BenchPrinter", "BenchPrinter");
    caps.duplex_long_edge = CapabilitySupport::Supported;
    caps.duplex_short_edge = CapabilitySupport::Supported;
    caps.color = CapabilitySupport::Supported;
    caps.monochrome = CapabilitySupport::Supported;
    caps.supported_formats.push(InputFormat::Pdf);
    caps
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let work = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("artifacts/print-bench")
        .join(format!("run-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work)?;

    println!("=== CrabPDF 0.9.4 Print Engine Benchmark ===");
    println!(
        "Platform: {} / {} (pointer_width={})",
        std::env::consts::OS,
        std::env::consts::ARCH,
        usize::BITS
    );

    // 1. PrintPlan::build latency across scales (1..10,000 pages)
    println!("\n[1] PrintPlan::build latency");
    let caps = duplex_pdf_caps();
    for &pages in &[1usize, 10, 100, 500, 1_000, 10_000] {
        let sizes = vec![
            PageSize {
                width: 595.28,
                height: 841.89,
            };
            pages
        ];
        let src = DocumentPrintSource {
            document_id: pages as u64,
            revision: 1,
            page_sizes_pt: &sizes,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let t0 = Instant::now();
        let std_plan = PrintPlan::build(&src, &PrintSettings::default(), &caps)?;
        let std_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let nup_plan = PrintPlan::build(
            &src,
            &PrintSettings {
                imposition: ImpositionMode::Nup {
                    layout: NupLayout::Four,
                    order: NupOrder::LeftToRightTopToBottom,
                    draw_borders: false,
                },
                duplex: DuplexMode::LongEdge,
                ..PrintSettings::default()
            },
            &caps,
        )?;
        let nup_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let booklet_plan = PrintPlan::build(
            &src,
            &PrintSettings {
                imposition: ImpositionMode::Booklet {
                    binding: BookletBinding::Left,
                    subset: BookletSubset::BothSides,
                },
                ..PrintSettings::default()
            },
            &caps,
        )?;
        let booklet_ms = t2.elapsed().as_secs_f64() * 1000.0;

        println!(
            "  pages={pages:>6}: standard={std_ms:>6.2} ms ({} faces) | 4-up+duplex={nup_ms:>6.2} ms ({} sheets) | booklet={booklet_ms:>6.2} ms ({} sheets)",
            std_plan.total_faces,
            nup_plan.sheets.len(),
            booklet_plan.sheets.len()
        );
    }

    // 2. Real PDFium benchmarks (preview latency, 0.9.3 legacy vs 0.9.4 vector/composed, banded raster)
    let pdfium = bind_pdfium()?;
    let cancel = CancelToken::new();

    println!("\n[2] Reactive First-Preview Latency & 32 MiB PreviewCache Hit");
    for &pages in &[10usize, 100, 1_000, 10_000] {
        let pdf_path = work.join(format!("doc-{pages}.pdf"));
        generate_pdf(&pdf_path, pages)?;
        let t_open = Instant::now();
        let mut engine = PdfiumEngine::new(&pdfium);
        engine.open_with_password(&pdf_path, None)?;
        let info = engine.print_source_info()?;
        let info_ms = t_open.elapsed().as_secs_f64() * 1000.0;

        let src = DocumentPrintSource {
            document_id: pages as u64,
            revision: info.revision,
            page_sizes_pt: &info.page_sizes,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let plan = PrintPlan::build(&src, &PrintSettings::default(), &caps)?;
        let doc = pdfium.load_pdf_from_file(&pdf_path, None)?;

        let t_prev = Instant::now();
        let raster = render_face_preview(
            &doc,
            plan.face_at(0).unwrap(),
            0,
            760,
            ColorMode::Color,
            true,
            &cancel,
        )?;
        let prev_ms = t_prev.elapsed().as_secs_f64() * 1000.0;

        let mut cache = PreviewCache::default();
        let key = PreviewKey {
            document_id: pages as u64,
            document_revision: info.revision,
            plan_generation: 1,
            face_index: 0,
            max_side_px: 760,
        };
        let raster_bytes = raster.rgba.len();
        cache.insert(key, raster);
        let t_hit = Instant::now();
        let hit = cache.get(&key);
        let hit_us = t_hit.elapsed().as_secs_f64() * 1_000_000.0;
        assert!(hit.is_some());

        println!(
            "  pages={pages:>6}: open+source_info={info_ms:>7.2} ms | first_preview_760px={prev_ms:>6.2} ms ({:.1} KiB) | cache_hit={hit_us:>5.2} us",
            raster_bytes as f64 / 1024.0
        );
    }

    println!("\n[3] 0.9.3 Legacy prepare_print vs 0.9.4 VectorDirectPdf vs VectorComposedPdf");
    for &pages in &[10usize, 100, 500] {
        let pdf_path = work.join(format!("cmp-{pages}.pdf"));
        generate_pdf(&pdf_path, pages)?;
        let source_bytes = fs::metadata(&pdf_path)?.len();
        let mut engine = PdfiumEngine::new(&pdfium);
        engine.open_with_password(&pdf_path, None)?;
        let info = engine.print_source_info()?;

        // Baseline 0.9.3: always copies every selected page into a brand new temporary PDF!
        let legacy_out = work.join(format!("legacy-{pages}.pdf"));
        let range = format!("1-{pages}");
        let t_leg = Instant::now();
        engine.prepare_print(&legacy_out, &range)?;
        let leg_ms = t_leg.elapsed().as_secs_f64() * 1000.0;
        let leg_bytes = fs::metadata(&legacy_out)?.len();

        // 0.9.4 VectorDirectPdf: zero copy, zero temp PDF reconstruction (fingerprint check only)
        let t_dir = Instant::now();
        let _fp = crabpdf_runtime::source::fingerprint(&pdf_path);
        let dir_ms = t_dir.elapsed().as_secs_f64() * 1000.0;

        // 0.9.4 VectorComposedPdf (4-up imposition): native vector Form XObjects
        let src = DocumentPrintSource {
            document_id: pages as u64,
            revision: info.revision,
            page_sizes_pt: &info.page_sizes,
            current_page: 0,
            has_unsaved_marks: false,
            is_native_pdf: true,
        };
        let nup_plan = PrintPlan::build(
            &src,
            &PrintSettings {
                imposition: ImpositionMode::Nup {
                    layout: NupLayout::Four,
                    order: NupOrder::LeftToRightTopToBottom,
                    draw_borders: false,
                },
                ..PrintSettings::default()
            },
            &caps,
        )?;
        let composed_out = work.join(format!("composed-4up-{pages}.pdf"));
        let doc = pdfium.load_pdf_from_file(&pdf_path, None)?;
        let t_comp = Instant::now();
        compose_vector_pdf(&pdfium, &doc, &nup_plan, &composed_out, &cancel, |_, _| {})?;
        let comp_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
        let comp_bytes = fs::metadata(&composed_out)?.len();

        println!(
            "  pages={pages:>4} (src={:>6.1} KiB): 0.9.3_prepare={leg_ms:>7.2} ms (tmp={:>6.1} KiB) | 0.9.4_direct={dir_ms:>5.2} ms (tmp=   0.0 KiB) | 0.9.4_4up_vec={comp_ms:>7.2} ms (tmp={:>6.1} KiB, {} faces)",
            source_bytes as f64 / 1024.0,
            leg_bytes as f64 / 1024.0,
            comp_bytes as f64 / 1024.0,
            nup_plan.total_faces
        );
    }

    println!(
        "\n[4] Bounded-Memory Banded Rasterization (A4 @ 150/300/600 DPI, x86 6 MiB vs x64 16 MiB)"
    );
    let single_pdf = work.join("single.pdf");
    generate_pdf(&single_pdf, 1)?;
    let single_doc = pdfium.load_pdf_from_file(&single_pdf, None)?;
    let single_sizes = [PageSize {
        width: 595.28,
        height: 841.89,
    }];
    let single_src = DocumentPrintSource {
        document_id: 1,
        revision: 0,
        page_sizes_pt: &single_sizes,
        current_page: 0,
        has_unsaved_marks: false,
        is_native_pdf: true,
    };
    let base_plan = PrintPlan::build(
        &single_src,
        &PrintSettings {
            selection: PageSelection::Current,
            scale: ScaleMode::Fit,
            ..PrintSettings::default()
        },
        &caps,
    )?;
    let face = base_plan.face_at(0).unwrap();

    for &dpi in &[150u32, 300, 600] {
        for &(label, budget_bytes) in &[
            ("x86-6MiB", DEFAULT_RENDER_BUFFER_X86),
            ("x64-16MiB", DEFAULT_RENDER_BUFFER_X64),
        ] {
            let budget = MemoryBudget::default().with_render_buffer_bytes(budget_bytes);
            let t0 = Instant::now();
            let stats = render_face_banded(
                &single_doc,
                face,
                BandedRenderOptions {
                    dpi,
                    color: ColorMode::Color,
                    include_annotations: true,
                    budget,
                },
                &cancel,
                |_region, _band| Ok(()),
            )?;
            let render_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let full_mib = (u64::from(stats.surface_width) * u64::from(stats.surface_height) * 4)
                as f64
                / (1024.0 * 1024.0);
            let peak_mib = stats.peak_buffer_bytes as f64 / (1024.0 * 1024.0);
            println!(
                "  A4 @ {dpi:>3} DPI [{label:>9}]: surface={}x{} (full={full_mib:>6.2} MiB) -> peak_band={peak_mib:>5.2} MiB ({:>2} bands, 2d={}) in {render_ms:>7.2} ms",
                stats.surface_width,
                stats.surface_height,
                stats.regions_rendered,
                stats.uses_2d_tiles
            );
        }
    }

    // Also measure streaming raster file export (BMP) at 300 DPI x86 budget
    let mut plan_300 = base_plan.clone();
    plan_300.effective_dpi = 300;
    let t_file = Instant::now();
    let (files, peak_file) = render_plan_to_raster_files(
        &single_doc,
        &plan_300,
        &work.join("raster-300"),
        MemoryBudget::default().with_render_buffer_bytes(DEFAULT_RENDER_BUFFER_X86),
        &cancel,
        |_, _| {},
    )?;
    let file_ms = t_file.elapsed().as_secs_f64() * 1000.0;
    let file_mib = fs::metadata(&files[0])?.len() as f64 / (1024.0 * 1024.0);
    println!(
        "  Streaming raster export A4 @ 300 DPI [x86-6MiB]: {} ({file_mib:.2} MiB on disk, peak_band={:.2} MiB) in {file_ms:.2} ms",
        files[0].file_name().unwrap_or_default().to_string_lossy(),
        peak_file as f64 / (1024.0 * 1024.0)
    );

    println!("\n[5] Read-Only OS Printer Discovery & Real Capabilities Query");
    let t_disc = Instant::now();
    let printers = discover_printers()?;
    let disc_ms = t_disc.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  discover_printers(): {} entries in {disc_ms:.2} ms",
        printers.len()
    );
    for p in &printers {
        if p.is_virtual_pdf {
            continue;
        }
        let t_q = Instant::now();
        match query_capabilities(&p.printer_name) {
            Ok(c) => {
                let q_ms = t_q.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "    - {:<34} status={:?} media={} dpi={} trays={} duplex=({:?}/{:?}) color={:?} ({q_ms:.2} ms)",
                    c.printer_name,
                    c.status,
                    c.media_sizes.len(),
                    c.resolutions.len(),
                    c.trays.len(),
                    c.duplex_long_edge,
                    c.duplex_short_edge,
                    c.color
                );
            }
            Err(err) => {
                println!("    - {:<34} error: {err}", p.printer_name);
            }
        }
    }

    let _ = fs::remove_dir_all(&work);
    Ok(())
}
