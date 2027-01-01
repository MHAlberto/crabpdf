//! Windows print adapter using `winprint 0.4.0` (PrintCapabilities, PrintTicketBuilder,
//! WinPdfPrinter, ImagePrinter) without adding any `unsafe` code to CrabPDF.
#![cfg(windows)]

use crabpdf_application::printing::{
    CapabilitySupport, ColorMode, DuplexMode, InputFormat, MediaSize, PaperTray, PrintPlan,
    PrinterCapabilities, PrinterStatus, RectMm, ResolutionDpi, capabilities::MediaType,
};
use std::{
    io,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use winprint::{
    printer::{
        FilePrinter, ImagePrinter, PrintOutcome, PrinterDevice, TimedPrinter, WinPdfPrinter,
    },
    ticket::{
        Copies, FeatureOptionPack, FeatureOptionPackWithPredefined, PageImageableSize,
        PredefinedCollation, PredefinedDuplexType, PredefinedPageBorderless,
        PredefinedPageOrientation, PredefinedPageOutputColor, PrintCapabilities, PrintTicket,
        PrintTicketBuilder,
    },
};

const PRINTER_ATTRIBUTE_WORK_OFFLINE: u32 = 0x0000_0400;

pub fn discover_printers() -> io::Result<Vec<PrinterCapabilities>> {
    let default_name = PrinterDevice::user_default()
        .ok()
        .flatten()
        .map(|d| d.os_name().to_string_lossy().into_owned());
    let devices = PrinterDevice::all().map_err(io::Error::other)?;
    let mut list = Vec::with_capacity(devices.len());
    for device in devices {
        let os_name = device.os_name().to_string_lossy().into_owned();
        let display = device.name().to_owned();
        let is_default = default_name.as_deref() == Some(os_name.as_str());
        let mut caps = PrinterCapabilities::unknown(os_name, display);
        caps.is_default = is_default;
        caps.status = if device.os_attributes() & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
            PrinterStatus::Offline
        } else {
            PrinterStatus::Ready
        };
        // Windows WinPdfPrinter / ImagePrinter deliver via Direct2D/XPS to Windows drivers.
        caps.supported_formats = vec![InputFormat::Pdf, InputFormat::Xps, InputFormat::Raster];
        list.push(caps);
    }
    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then(a.display_name.cmp(&b.display_name))
    });
    Ok(list)
}

/// Queries full hardware PrintCapabilities and imageable area for a single selected printer.
pub fn query_capabilities(printer_name: &str) -> io::Result<PrinterCapabilities> {
    let device = resolve_device(printer_name)?;
    let os_name = device.os_name().to_string_lossy().into_owned();
    let display = device.name().to_owned();
    let default_name = PrinterDevice::user_default()
        .ok()
        .flatten()
        .map(|d| d.os_name().to_string_lossy().into_owned());

    let mut caps = PrinterCapabilities::unknown(os_name.clone(), display);
    caps.is_default = default_name.as_deref() == Some(os_name.as_str());
    caps.status = if device.os_attributes() & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        PrinterStatus::Offline
    } else {
        PrinterStatus::Ready
    };
    caps.supported_formats = vec![InputFormat::Pdf, InputFormat::Xps, InputFormat::Raster];

    let Ok(win_caps) = PrintCapabilities::fetch(&device) else {
        return Ok(caps);
    };

    // Media sizes + real imageable size for the first/default media size (bounded to avoid slow drivers).
    let mut media_sizes = Vec::new();
    for (idx, media) in win_caps.page_media_sizes().take(48).enumerate() {
        let size = media.size();
        let w_mm = f64::from(size.width_in_micron()) / 1000.0;
        let h_mm = f64::from(size.height_in_micron()) / 1000.0;
        if w_mm < 20.0 || h_mm < 20.0 {
            continue;
        }
        let id = media
            .option()
            .name
            .as_ref()
            .map(|n| n.local_name.clone())
            .unwrap_or_else(|| format!("media_{idx}"));
        let name = media
            .display_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{id} ({w_mm:.0} × {h_mm:.0} mm)"));
        let imageable_mm = if idx < 4 {
            PageImageableSize::try_fetch(&device, media)
                .ok()
                .map(|img| {
                    RectMm::new(
                        f64::from(img.origin.width_in_micron()) / 1000.0,
                        f64::from(img.origin.height_in_micron()) / 1000.0,
                        f64::from(img.extent.width_in_micron()) / 1000.0,
                        f64::from(img.extent.height_in_micron()) / 1000.0,
                    )
                })
        } else {
            None
        };
        if !media_sizes.iter().any(|m: &MediaSize| m.id == id) {
            media_sizes.push(MediaSize {
                id,
                name,
                width_mm: w_mm,
                height_mm: h_mm,
                imageable_mm,
            });
        }
    }
    if let Some(first) = media_sizes.first() {
        caps.default_media_id = Some(first.id.clone());
    }
    caps.media_sizes = media_sizes;

    // Resolutions
    let mut resolutions: Vec<ResolutionDpi> = win_caps
        .page_resolutions()
        .filter_map(|r| {
            let (x, y) = r.dpi();
            (x >= 72 && y >= 72).then_some(ResolutionDpi { x, y })
        })
        .collect();
    resolutions.sort();
    resolutions.dedup();
    caps.default_dpi = resolutions
        .iter()
        .copied()
        .min_by_key(|r| r.effective().abs_diff(300));
    caps.resolutions = resolutions;

    // Input trays
    caps.trays = win_caps
        .input_bins()
        .enumerate()
        .map(|(i, bin)| {
            let id = bin
                .option()
                .name
                .as_ref()
                .map(|n| n.local_name.clone())
                .unwrap_or_else(|| format!("bin_{i}"));
            let name = bin
                .display_name()
                .map(str::to_owned)
                .unwrap_or_else(|| id.clone());
            PaperTray { id, name }
        })
        .collect();

    // Media types
    caps.media_types = win_caps
        .page_media_types()
        .enumerate()
        .map(|(i, mt)| {
            let id = mt
                .option()
                .name
                .as_ref()
                .map(|n| n.local_name.clone())
                .unwrap_or_else(|| format!("type_{i}"));
            let name = mt
                .display_name()
                .map(str::to_owned)
                .unwrap_or_else(|| id.clone());
            MediaType { id, name }
        })
        .collect();

    // Copies & Collation
    caps.max_copies = win_caps.max_copies().map(|c| u32::from(c.0));
    let collations: Vec<_> = win_caps
        .collations()
        .filter_map(|c| c.as_predefined_name())
        .collect();
    if !collations.is_empty() {
        caps.collate = if collations.contains(&PredefinedCollation::Collated) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
    }

    // Color / Monochrome
    let colors: Vec<_> = win_caps
        .page_output_colors()
        .filter_map(|c| c.as_predefined_name())
        .collect();
    if !colors.is_empty() {
        caps.color = if colors.contains(&PredefinedPageOutputColor::Color) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
        caps.monochrome = if colors.contains(&PredefinedPageOutputColor::Grayscale)
            || colors.contains(&PredefinedPageOutputColor::Monochrome)
        {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
    }

    // Duplex
    let duplexes: Vec<_> = win_caps
        .duplexes()
        .filter_map(|d| d.as_predefined_name())
        .collect();
    if !duplexes.is_empty() {
        caps.duplex_long_edge = if duplexes.contains(&PredefinedDuplexType::TwoSidedLongEdge) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
        caps.duplex_short_edge = if duplexes.contains(&PredefinedDuplexType::TwoSidedShortEdge) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
    }

    // Borderless
    let borderless_opts: Vec<_> = win_caps
        .page_borderless_options()
        .filter_map(|b| b.as_predefined_name())
        .collect();
    if !borderless_opts.is_empty() {
        caps.borderless = if borderless_opts.contains(&PredefinedPageBorderless::Borderless) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
    }

    Ok(caps)
}

fn resolve_device(printer_name: &str) -> io::Result<PrinterDevice> {
    if printer_name.is_empty() {
        PrinterDevice::user_default()
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("No hay ninguna impresora predeterminada configurada."))
    } else {
        PrinterDevice::all()
            .map_err(io::Error::other)?
            .into_iter()
            .find(|p| p.os_name() == printer_name || p.name() == printer_name)
            .ok_or_else(|| {
                io::Error::other(format!(
                    "La impresora «{printer_name}» no está disponible en el sistema."
                ))
            })
    }
}

fn build_ticket(device: &PrinterDevice, plan: &PrintPlan) -> io::Result<PrintTicket> {
    let mut builder = PrintTicketBuilder::new(device).map_err(io::Error::other)?;
    let win_caps = PrintCapabilities::fetch(device).ok();

    // Scaling: when host already scaled/composed the sheets, explicitly request None to avoid double scaling.
    let scaling_opt = if plan.delegation.scaling_in_host {
        "None"
    } else {
        match plan.scale {
            crabpdf_application::printing::ScaleMode::Actual
            | crabpdf_application::printing::ScaleMode::CustomPercent(_) => "None",
            crabpdf_application::printing::ScaleMode::Fit
            | crabpdf_application::printing::ScaleMode::ShrinkToFit => {
                "FitApplicationMediaSizeToPageImageableSize"
            }
        }
    };
    let scaling_xml = format!(
        r#"<psf:PrintTicket xmlns:psf="http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework" xmlns:psk="http://schemas.microsoft.com/windows/2003/08/printing/printschemakeywords" version="1"><psf:Feature name="psk:PageScaling"><psf:Option name="psk:{scaling_opt}"/></psf:Feature></psf:PrintTicket>"#
    );
    let _ = builder.merge(PrintTicket::from_xml(scaling_xml.into_bytes()));

    if plan.delegation.copies_in_driver && plan.copies > 1 {
        let count = u16::try_from(plan.copies).unwrap_or(u16::MAX);
        let _ = builder.merge(Copies(count));
    }

    if let Some(caps) = &win_caps {
        if let Some(media) = caps.page_media_sizes().find(|m| {
            m.option()
                .name
                .as_ref()
                .is_some_and(|n| n.local_name.eq_ignore_ascii_case(&plan.paper_id))
        }) {
            let _ = builder.merge(media);
        }

        if let Some(tray_id) = &plan.tray_id
            && let Some(bin) = caps.input_bins().find(|b| {
                b.option()
                    .name
                    .as_ref()
                    .is_some_and(|n| n.local_name.eq_ignore_ascii_case(tray_id))
                    || b.display_name()
                        .is_some_and(|d| d.eq_ignore_ascii_case(tray_id))
            })
        {
            let _ = builder.merge(bin);
        }

        if let Some(mt_id) = &plan.media_type_id
            && let Some(mt) = caps.page_media_types().find(|m| {
                m.option()
                    .name
                    .as_ref()
                    .is_some_and(|n| n.local_name.eq_ignore_ascii_case(mt_id))
            })
        {
            let _ = builder.merge(mt);
        }

        if !plan.delegation.rotation_in_host {
            let wanted_orient = if plan.landscape_sheet {
                PredefinedPageOrientation::Landscape
            } else {
                PredefinedPageOrientation::Portrait
            };
            if let Some(orient) = caps
                .page_orientations()
                .find(|o| o.as_predefined_name() == Some(wanted_orient))
            {
                let _ = builder.merge(orient);
            }
        }

        if let Some(duplex) = plan.delegation.duplex_in_driver {
            let wanted = match duplex {
                DuplexMode::LongEdge => PredefinedDuplexType::TwoSidedLongEdge,
                DuplexMode::ShortEdge => PredefinedDuplexType::TwoSidedShortEdge,
                _ => PredefinedDuplexType::OneSided,
            };
            if let Some(opt) = caps
                .duplexes()
                .find(|d| d.as_predefined_name() == Some(wanted))
            {
                let _ = builder.merge(opt);
            }
        }

        if plan.delegation.color_in_driver {
            let wanted_color = match plan.color {
                ColorMode::Color => PredefinedPageOutputColor::Color,
                ColorMode::Grayscale => PredefinedPageOutputColor::Grayscale,
            };
            let matched = caps
                .page_output_colors()
                .find(|c| c.as_predefined_name() == Some(wanted_color))
                .or_else(|| {
                    (plan.color == ColorMode::Grayscale).then(|| {
                        caps.page_output_colors().find(|c| {
                            c.as_predefined_name() == Some(PredefinedPageOutputColor::Monochrome)
                        })
                    })?
                });
            if let Some(opt) = matched {
                let _ = builder.merge(opt);
            }
        }

        if plan.delegation.copies_in_driver {
            let wanted = if plan.collate {
                PredefinedCollation::Collated
            } else {
                PredefinedCollation::Uncollated
            };
            if let Some(opt) = caps
                .collations()
                .find(|c| c.as_predefined_name() == Some(wanted))
            {
                let _ = builder.merge(opt);
            }
        }

        if plan.borderless
            && let Some(opt) = caps
                .page_borderless_options()
                .find(|b| b.as_predefined_name() == Some(PredefinedPageBorderless::Borderless))
        {
            let _ = builder.merge(opt);
        }

        if let Some(res) = caps
            .page_resolutions()
            .min_by_key(|r| r.dpi().0.max(r.dpi().1).abs_diff(plan.effective_dpi))
        {
            let _ = builder.merge(res);
        }
    }

    builder.build().map_err(io::Error::other)
}

pub fn submit_pdf(
    path: &Path,
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    if cancelled.load(Ordering::Acquire) {
        return Ok((false, None));
    }
    let device = resolve_device(&plan.printer_name)?;
    if device.os_attributes() & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        return Err(io::Error::other(format!(
            "La impresora «{}» figura sin conexión.",
            device.name()
        )));
    }
    let ticket = build_ticket(&device, plan)?;
    let host_copies = if plan.delegation.copies_in_driver {
        1
    } else {
        plan.copies.max(1)
    };
    let timeout_secs = (180_u64 + (plan.total_faces as u64).saturating_mul(2)).min(1800);

    for copy_idx in 0..host_copies {
        if cancelled.load(Ordering::Acquire) {
            return Ok((false, None));
        }
        let mut driver = WinPdfPrinter::new(device.clone());
        driver.override_render_dpi(plan.effective_dpi, plan.effective_dpi);
        driver.set_timeout(Some(Duration::from_secs(timeout_secs)));
        let outcome = driver
            .print_with_progress(path, ticket.clone(), &mut |progress| {
                let total = (progress.total() as usize).max(1) * host_copies as usize;
                let current = copy_idx as usize * (progress.total() as usize).max(1)
                    + progress.current() as usize;
                on_progress(current, total);
                if cancelled.load(Ordering::Acquire) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .map_err(io::Error::other)?;
        if outcome != PrintOutcome::Completed {
            return Ok((false, None));
        }
    }
    Ok((true, None))
}

pub fn submit_raster_files(
    files: &[PathBuf],
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    if cancelled.load(Ordering::Acquire) {
        return Ok((false, None));
    }
    let device = resolve_device(&plan.printer_name)?;
    if device.os_attributes() & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        return Err(io::Error::other(format!(
            "La impresora «{}» figura sin conexión.",
            device.name()
        )));
    }
    let ticket = build_ticket(&device, plan)?;
    let host_copies = if plan.delegation.copies_in_driver {
        1
    } else {
        plan.copies.max(1)
    };
    let total = files.len().saturating_mul(host_copies as usize).max(1);
    let mut done = 0usize;

    for _copy in 0..host_copies {
        for file in files {
            if cancelled.load(Ordering::Acquire) {
                return Ok((false, None));
            }
            let mut driver = ImagePrinter::new(device.clone());
            driver.set_timeout(Some(Duration::from_secs(180)));
            let outcome = driver
                .print_with_progress(file, ticket.clone(), &mut |_| {
                    if cancelled.load(Ordering::Acquire) {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
                .map_err(io::Error::other)?;
            if outcome != PrintOutcome::Completed {
                return Ok((false, None));
            }
            done += 1;
            on_progress(done, total);
        }
    }
    Ok((true, None))
}

pub fn cancel_os_job(_os_job_id: &str) -> io::Result<()> {
    // WinPdfPrinter cancels directly via ControlFlow::Break during spooler submission.
    Ok(())
}
