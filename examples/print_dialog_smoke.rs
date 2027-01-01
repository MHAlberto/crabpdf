//! Captures real desktop screenshots of CrabPDF 0.9.4's redesigned two-panel print dialog
//! (light & dark themes) using isolated preferences and zero physical printing.
//!
//! Run with PDFium installed:
//!   $env:RUST_READER_PDFIUM = (Resolve-Path 'native/pdfium.dll').Path
//!   cargo run --locked --offline --example print_dialog_smoke -- artifacts/print-ui

use crabpdf::commands::Action;
use crabpdf::ui::ReaderApp;
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct PrintDialogSmoke {
    app: ReaderApp,
    output: PathBuf,
    phase: usize,
    print_opened: bool,
    capture_pending: bool,
    settled: Option<Instant>,
    started: Instant,
    outcome: Arc<Mutex<Option<Result<(), String>>>>,
}

const SHOTS: [&str; 2] = ["01-print-dialog-light", "02-print-dialog-dark"];

impl PrintDialogSmoke {
    fn finish(&mut self, ctx: &egui::Context, result: Result<(), String>) {
        if let Ok(mut outcome) = self.outcome.lock() {
            *outcome = Some(result);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn advance(&mut self, ctx: &egui::Context) {
        self.phase += 1;
        self.capture_pending = false;
        self.settled = None;
        match self.phase {
            1 => {
                self.app.toggle_theme(ctx);
            }
            _ => self.finish(ctx, Ok(())),
        }
    }
}

impl eframe::App for PrintDialogSmoke {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
        if self.started.elapsed() > Duration::from_secs(45) {
            self.finish(ctx, Err("Timeout waiting for print dialog smoke.".into()));
            return;
        }
        let screenshots = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(Arc::clone(image))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        });
        for screenshot in screenshots {
            if !self.capture_pending || self.phase >= SHOTS.len() {
                continue;
            }
            let path = self.output.join(format!("{}.png", SHOTS[self.phase]));
            let bytes: Vec<u8> = screenshot
                .pixels
                .iter()
                .flat_map(|p| p.to_array())
                .collect();
            if let Err(error) = image::save_buffer(
                &path,
                &bytes,
                screenshot.width() as u32,
                screenshot.height() as u32,
                image::ColorType::Rgba8,
            ) {
                self.finish(ctx, Err(error.to_string()));
                return;
            }
            println!("Saved {}", path.display());
            self.advance(ctx);
        }
        let doc_ready = self.app.state().document.is_some();
        if doc_ready && !self.print_opened {
            self.app.execute(Action::Print, ctx);
            self.print_opened = true;
            self.settled = None;
        }
        if doc_ready && self.print_opened && !self.capture_pending {
            let settled = self.settled.get_or_insert_with(Instant::now);
            // Allow ~1200 ms for async printer discovery + reactive PDFium preview rasterization.
            if settled.elapsed() > Duration::from_millis(1200) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                self.capture_pending = true;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("artifacts/print-ui"));
    std::fs::create_dir_all(&output)?;
    let outcome = Arc::new(Mutex::new(None));
    let result = Arc::clone(&outcome);
    let options = eframe::NativeOptions {
        viewport: crabpdf::branding::viewport().with_inner_size([1120.0, 780.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "crabpdf-print-dialog-smoke",
        options,
        Box::new(move |cc| {
            let mut app = ReaderApp::with_config(cc, None, None);
            let fixture =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reading-sample.pdf");
            app.open_path(fixture);
            Ok(Box::new(PrintDialogSmoke {
                app,
                output,
                phase: 0,
                print_opened: false,
                capture_pending: false,
                settled: None,
                started: Instant::now(),
                outcome,
            }))
        }),
    )?;
    let status = result
        .lock()
        .map_err(|_| "Cannot read print dialog smoke result")?
        .take()
        .ok_or("Window closed before print dialog smoke finished")?;
    status.map_err(Into::into)
}
