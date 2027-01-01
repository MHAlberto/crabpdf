//! CUPS printing adapter for Linux (and shared CUPS parsing helpers for macOS).
#![cfg(unix)]

use crabpdf_application::printing::{
    CapabilitySupport, ColorMode, DuplexMode, InputFormat, MediaSize, PaperTray, PrintPlan,
    PrinterCapabilities, PrinterStatus, ResolutionDpi, capabilities::MediaType,
};
use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub fn discover_printers() -> io::Result<Vec<PrinterCapabilities>> {
    let default_name = query_default_printer();
    let output = match Command::new("/usr/bin/lpstat").arg("-p").output() {
        Ok(out) => out,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(io::Error::other(format!(
                "No se pudo consultar CUPS (lpstat): {err}"
            )));
        }
    };

    let mut list = Vec::new();
    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines().take(256) {
            if let Some((name, status)) = parse_lpstat_printer_line(line) {
                let mut caps = PrinterCapabilities::unknown(name.clone(), name.clone());
                caps.is_default = default_name.as_deref() == Some(name.as_str());
                caps.status = status;
                caps.supported_formats = vec![InputFormat::Pdf, InputFormat::Raster];
                list.push(caps);
            }
        }
    }
    if list.is_empty() {
        // Fallback to `lpstat -e` for network/IPP Everywhere queues.
        let fallback = Command::new("/usr/bin/lpstat").arg("-e").output()?;
        if fallback.status.success() {
            for line in String::from_utf8_lossy(&fallback.stdout).lines().take(256) {
                let name = line.trim();
                if !name.is_empty() && name.len() < 256 {
                    let mut caps = PrinterCapabilities::unknown(name, name);
                    caps.is_default = default_name.as_deref() == Some(name);
                    caps.status = PrinterStatus::Ready;
                    caps.supported_formats = vec![InputFormat::Pdf, InputFormat::Raster];
                    list.push(caps);
                }
            }
        }
    }
    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then(a.display_name.cmp(&b.display_name))
    });
    Ok(list)
}

pub fn query_capabilities(printer_name: &str) -> io::Result<PrinterCapabilities> {
    let default_name = query_default_printer();
    let target = if printer_name.is_empty() {
        default_name
            .clone()
            .ok_or_else(|| io::Error::other("No hay impresora predeterminada en CUPS."))?
    } else {
        printer_name.to_owned()
    };

    let mut caps = PrinterCapabilities::unknown(target.clone(), target.clone());
    caps.is_default = default_name.as_deref() == Some(target.as_str());
    caps.supported_formats = vec![InputFormat::Pdf, InputFormat::Raster];

    if let Ok(status_out) = Command::new("/usr/bin/lpstat")
        .args(["-p", &target])
        .output()
        && status_out.status.success()
        && let Some((_, status)) =
            parse_lpstat_printer_line(&String::from_utf8_lossy(&status_out.stdout))
    {
        caps.status = status;
    }

    if let Ok(opts_out) = Command::new("/usr/bin/lpoptions")
        .args(["-p", &target, "-l"])
        .output()
        && opts_out.status.success()
    {
        parse_lpoptions_into_capabilities(&String::from_utf8_lossy(&opts_out.stdout), &mut caps);
    }

    Ok(caps)
}

fn query_default_printer() -> Option<String> {
    let out = Command::new("/usr/bin/lpstat").arg("-d").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split(':')
        .nth(1)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(crate) fn parse_lpstat_printer_line(line: &str) -> Option<(String, PrinterStatus)> {
    let rest = line
        .strip_prefix("printer ")
        .or_else(|| line.strip_prefix("impresora "))?;
    let name = rest.split_whitespace().next()?.to_owned();
    if name.is_empty() || name.len() >= 256 {
        return None;
    }
    let lower = rest.to_ascii_lowercase();
    let status = if lower.contains("disabled")
        || lower.contains("deshabilitad")
        || lower.contains("paused")
    {
        PrinterStatus::Paused
    } else if lower.contains("printing") || lower.contains("imprimiendo") {
        PrinterStatus::Busy
    } else if lower.contains("offline") || lower.contains("unreachable") {
        PrinterStatus::Offline
    } else if lower.contains("idle") || lower.contains("inactiva") || lower.contains("enabled") {
        PrinterStatus::Ready
    } else {
        PrinterStatus::Unknown
    };
    Some((name, status))
}

pub(crate) fn parse_lpoptions_into_capabilities(text: &str, caps: &mut PrinterCapabilities) {
    for line in text.lines() {
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        let key = lhs.split('/').next().unwrap_or("").trim();
        let tokens: Vec<&str> = rhs.split_whitespace().collect();
        match key {
            "PageSize" | "media" => {
                for raw in &tokens {
                    let is_def = raw.starts_with('*');
                    let id = raw.trim_start_matches('*');
                    if let Some(media) = map_cups_media(id) {
                        if is_def {
                            caps.default_media_id = Some(media.id.clone());
                        }
                        if !caps.media_sizes.iter().any(|m| m.id == media.id) {
                            caps.media_sizes.push(media);
                        }
                    }
                }
            }
            "Duplex" | "sides" => {
                let mut long_ok = false;
                let mut short_ok = false;
                for raw in &tokens {
                    let val = raw.trim_start_matches('*').to_ascii_lowercase();
                    if val.contains("notumble") || val.contains("long-edge") {
                        long_ok = true;
                    }
                    if val.contains("tumble") && !val.contains("notumble")
                        || val.contains("short-edge")
                    {
                        short_ok = true;
                    }
                }
                caps.duplex_long_edge = if long_ok {
                    CapabilitySupport::Supported
                } else {
                    CapabilitySupport::Unsupported
                };
                caps.duplex_short_edge = if short_ok {
                    CapabilitySupport::Supported
                } else {
                    CapabilitySupport::Unsupported
                };
            }
            "ColorModel" | "print-color-mode" => {
                let mut color_ok = false;
                let mut mono_ok = false;
                for raw in &tokens {
                    let val = raw.trim_start_matches('*').to_ascii_lowercase();
                    if val.contains("rgb") || val.contains("cmyk") || val == "color" {
                        color_ok = true;
                    }
                    if val.contains("gray") || val.contains("mono") || val.contains("black") {
                        mono_ok = true;
                    }
                }
                caps.color = if color_ok {
                    CapabilitySupport::Supported
                } else {
                    CapabilitySupport::Unsupported
                };
                caps.monochrome = if mono_ok {
                    CapabilitySupport::Supported
                } else {
                    CapabilitySupport::Unsupported
                };
            }
            "Resolution" | "printer-resolution" => {
                for raw in &tokens {
                    let is_def = raw.starts_with('*');
                    let val = raw.trim_start_matches('*');
                    if let Some(dpi) = parse_dpi_token(val) {
                        if is_def {
                            caps.default_dpi = Some(dpi);
                        }
                        if !caps.resolutions.contains(&dpi) {
                            caps.resolutions.push(dpi);
                        }
                    }
                }
                caps.resolutions.sort();
            }
            "InputSlot" | "media-source" => {
                for raw in &tokens {
                    let id = raw.trim_start_matches('*');
                    if !id.is_empty() && !caps.trays.iter().any(|t| t.id == id) {
                        caps.trays.push(PaperTray {
                            id: id.to_owned(),
                            name: id.to_owned(),
                        });
                    }
                }
            }
            "MediaType" | "media-type" => {
                for raw in &tokens {
                    let id = raw.trim_start_matches('*');
                    if !id.is_empty() && !caps.media_types.iter().any(|t| t.id == id) {
                        caps.media_types.push(MediaType {
                            id: id.to_owned(),
                            name: id.to_owned(),
                        });
                    }
                }
            }
            "Collate" => {
                let has_true = tokens
                    .iter()
                    .any(|t| t.trim_start_matches('*').eq_ignore_ascii_case("true"));
                caps.collate = if has_true {
                    CapabilitySupport::Supported
                } else {
                    CapabilitySupport::Unsupported
                };
            }
            _ => {}
        }
    }
}

fn parse_dpi_token(raw: &str) -> Option<ResolutionDpi> {
    let digits: String = raw
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == 'x' || *c == 'X')
        .collect();
    if let Some((x, y)) = digits.split_once(['x', 'X']) {
        let x = x.parse::<u32>().ok()?;
        let y = y.parse::<u32>().ok()?;
        (x >= 72 && y >= 72).then_some(ResolutionDpi { x, y })
    } else {
        let d = digits.parse::<u32>().ok()?;
        (d >= 72).then_some(ResolutionDpi::uniform(d))
    }
}

fn map_cups_media(id: &str) -> Option<MediaSize> {
    let lower = id.to_ascii_lowercase();
    if lower.contains("a4") {
        let mut m = MediaSize::a4();
        m.id = id.to_owned();
        return Some(m);
    }
    if lower.contains("letter") {
        let mut m = MediaSize::letter();
        m.id = id.to_owned();
        return Some(m);
    }
    if lower.contains("legal") {
        let mut m = MediaSize::legal();
        m.id = id.to_owned();
        return Some(m);
    }
    if lower.contains("a3") {
        let mut m = MediaSize::a3();
        m.id = id.to_owned();
        return Some(m);
    }
    if lower.contains("a5") {
        let mut m = MediaSize::a5();
        m.id = id.to_owned();
        return Some(m);
    }
    if lower.contains("a0") {
        let mut m = MediaSize::a0();
        m.id = id.to_owned();
        return Some(m);
    }
    None
}

pub(crate) fn parse_cups_request_id(stdout: &str) -> Option<String> {
    // CUPS prints: `request id is <queue>-<number> (1 file(s))`
    let after = stdout.split("request id is ").nth(1)?;
    let id = after.split_whitespace().next()?;
    (!id.is_empty() && id.len() < 128).then(|| id.to_owned())
}

fn build_lp_args(plan: &PrintPlan) -> Vec<String> {
    let mut args = Vec::new();
    if !plan.printer_name.is_empty() {
        args.push("-d".into());
        args.push(plan.printer_name.clone());
    }
    if plan.delegation.copies_in_driver && plan.copies > 1 {
        args.push("-n".into());
        args.push(plan.copies.to_string());
        args.push("-o".into());
        args.push(if plan.collate {
            "collate=true".into()
        } else {
            "collate=false".into()
        });
    }
    // Scaling: never double-scale if host already composed sheets.
    args.push("-o".into());
    args.push(if plan.delegation.scaling_in_host {
        "print-scaling=none".into()
    } else {
        match plan.scale {
            crabpdf_application::printing::ScaleMode::Fit
            | crabpdf_application::printing::ScaleMode::ShrinkToFit => "print-scaling=fit".into(),
            _ => "print-scaling=none".into(),
        }
    });
    if !plan.paper_id.is_empty() {
        args.push("-o".into());
        args.push(format!("media={}", plan.paper_id));
    }
    if let Some(tray) = &plan.tray_id {
        args.push("-o".into());
        args.push(format!("InputSlot={tray}"));
    }
    if let Some(mt) = &plan.media_type_id {
        args.push("-o".into());
        args.push(format!("MediaType={mt}"));
    }
    if let Some(duplex) = plan.delegation.duplex_in_driver {
        args.push("-o".into());
        args.push(match duplex {
            DuplexMode::LongEdge => "sides=two-sided-long-edge".into(),
            DuplexMode::ShortEdge => "sides=two-sided-short-edge".into(),
            _ => "sides=one-sided".into(),
        });
    }
    if plan.delegation.color_in_driver {
        args.push("-o".into());
        args.push(match plan.color {
            ColorMode::Color => "print-color-mode=color".into(),
            ColorMode::Grayscale => "print-color-mode=monochrome".into(),
        });
    }
    if !plan.delegation.rotation_in_host && plan.landscape_sheet {
        args.push("-o".into());
        args.push("landscape".into());
    }
    args
}

pub fn submit_pdf(
    path: &Path,
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    submit_files(&[path.to_path_buf()], plan, cancelled, &mut on_progress)
}

pub fn submit_raster_files(
    files: &[PathBuf],
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    submit_files(files, plan, cancelled, &mut on_progress)
}

fn submit_files(
    files: &[PathBuf],
    plan: &PrintPlan,
    cancelled: &AtomicBool,
    on_progress: &mut impl FnMut(usize, usize),
) -> io::Result<(bool, Option<String>)> {
    if cancelled.load(Ordering::Acquire) {
        return Ok((false, None));
    }
    let host_copies = if plan.delegation.copies_in_driver {
        1
    } else {
        plan.copies.max(1)
    };
    let mut last_job_id: Option<String> = None;
    let total = host_copies as usize;
    for copy_idx in 0..host_copies {
        if cancelled.load(Ordering::Acquire) {
            if let Some(id) = &last_job_id {
                let _ = cancel_os_job(id);
            }
            return Ok((false, last_job_id));
        }
        let mut command = Command::new("/usr/bin/lp");
        command.args(build_lp_args(plan)).arg("--");
        for f in files {
            command.arg(f);
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let began = Instant::now();
        let timeout = Duration::from_secs(90);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let output = child.wait_with_output()?;
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if let Some(id) = parse_cups_request_id(&stdout) {
                        last_job_id = Some(id);
                    }
                    if !status.success() {
                        let detail = stderr.trim();
                        return Err(io::Error::other(if detail.is_empty() {
                            "CUPS rechazó el trabajo de impresión.".to_owned()
                        } else {
                            format!("CUPS rechazó el trabajo de impresión: {detail}")
                        }));
                    }
                    on_progress(copy_idx as usize + 1, total);
                    break;
                }
                Ok(None) => {
                    if cancelled.load(Ordering::Acquire) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Ok((false, last_job_id));
                    }
                    if began.elapsed() > timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(io::Error::other(
                            "CUPS tardó demasiado en aceptar el trabajo.",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
    }
    Ok((true, last_job_id))
}

pub fn cancel_os_job(os_job_id: &str) -> io::Result<()> {
    // Only cancel jobs explicitly created by CrabPDF (validated safe token without leading `-`).
    if os_job_id.is_empty()
        || os_job_id.starts_with('-')
        || !os_job_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(io::Error::other("Identificador de trabajo CUPS inválido."));
    }
    let status = Command::new("/usr/bin/cancel")
        .arg(os_job_id)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "No se pudo cancelar el trabajo CUPS {os_job_id}."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cups_lpstat_lpoptions_and_request_id() {
        let (name, status) =
            parse_lpstat_printer_line("printer Office_Laser is idle.  enabled since Mon").unwrap();
        assert_eq!(name, "Office_Laser");
        assert_eq!(status, PrinterStatus::Ready);

        let mut caps = PrinterCapabilities::unknown("Office_Laser", "Office_Laser");
        let sample = "\
PageSize/Media Size: Letter *A4 Legal
Duplex/2-Sided Printing: None *DuplexNoTumble DuplexTumble
ColorModel/Color Mode: *RGB Gray
Resolution/Output Resolution: 300dpi *600dpi 1200x600dpi
InputSlot/Media Source: *Tray1 Tray2
Collate/Collate: *True False
";
        parse_lpoptions_into_capabilities(sample, &mut caps);
        assert_eq!(caps.default_media_id.as_deref(), Some("A4"));
        assert_eq!(caps.duplex_long_edge, CapabilitySupport::Supported);
        assert_eq!(caps.duplex_short_edge, CapabilitySupport::Supported);
        assert_eq!(caps.color, CapabilitySupport::Supported);
        assert_eq!(caps.monochrome, CapabilitySupport::Supported);
        assert_eq!(caps.collate, CapabilitySupport::Supported);
        assert_eq!(caps.trays.len(), 2);
        assert_eq!(caps.default_dpi, Some(ResolutionDpi::uniform(600)));

        assert_eq!(
            parse_cups_request_id("request id is Office_Laser-128 (1 file(s))\n").as_deref(),
            Some("Office_Laser-128")
        );
    }
}
