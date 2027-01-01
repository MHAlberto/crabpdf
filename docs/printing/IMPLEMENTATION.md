# Implementación — CrabPDF Print Engine (0.9.4)

Este documento detalla el mapa exacto de módulos añadidos o refactorizados en la versión 0.9.4 y las decisiones clave de ingeniería.

## 1. Mapa de módulos

### Dominio puro (`crates/application/src/printing/`)
- [mod.rs](../../crates/application/src/printing/mod.rs): re-exportación estable del dominio de impresión.
- [capabilities.rs](../../crates/application/src/printing/capabilities.rs): `PrinterCapabilities`, `CapabilitySupport` (`Supported` / `Unsupported` / `Unknown`), `PrinterStatus`, `MediaSize` (catálogo ISO/ANSI A0–A5, Carta, Oficio), `ResolutionDpi`, `PaperTray`, `MediaType`, `InputFormat` y objetivo virtual `PrinterCapabilities::save_as_pdf()`.
- [settings.rs](../../crates/application/src/printing/settings.rs): `PrintSettings`, `PageSelection` (incluye `SelectedRegion`), `PageSubset`, `ScaleMode`, `Orientation`, `DuplexMode` (incluye `ManualOddFirst`/`ManualEvenFirst`), `ImpositionMode` (`Standard`, `Nup { 2, 4, 6, 9, 16 }`, `Booklet`), `MarginsMm`, `BindingGutterMm`, `BackendPolicy`, `PrinterProfile` persistible por impresora y `parse_cli_print_settings`.
- [ranges.rs](../../crates/application/src/printing/ranges.rs): analizador estricto de rangos con cota de seguridad `MAX_PRINT_PAGES`, detección de rangos invertidos/vacíos/fuera de límite, filtros par/impar y orden inverso.
- [geometry.rs](../../crates/application/src/printing/geometry.rs): conversiones de doble precisión (`MM_PER_INCH`, `PT_PER_INCH`, `pt_to_px_checked`), rectángulos físicos `RectPt` y `compute_slot_transform` (escalado real/ajustar/reducir/porcentaje, autorrotación y centrado con recorte de región).
- [imposition.rs](../../crates/application/src/printing/imposition.rs): imposición matemática para 1-up, N-up en los 4 órdenes de lectura (`L→R T→B`, `R→L T→B`, `T→B L→R`, `T→B R→L`), folletos saddle-stitch (`booklet_sheet_slots`, con encuadernación izquierda/derecha e inserción de caras en blanco cuando el total no es múltiplo de 4), alternancia de márgenes de encuadernación en dúplex y separación en pasadas de dúplex manual.
- [plan.rs](../../crates/application/src/printing/plan.rs): `PrintPlan::build` (reconciliación estricta frente a `PrinterCapabilities`, emisión de advertencias explícitas cuando un dispositivo no admite dúplex/color/copias, cálculo de `DriverDelegation`) y máquina de estados `PrintJobState`.

### Motor runtime (`crates/runtime/src/printing/` y `crates/runtime/src/pdfium/export.rs`)
- [cancel.rs](../../crates/runtime/src/printing/cancel.rs): `CancelToken` cooperativo compartible entre hilos mediante `Arc<AtomicBool>`.
- [budget.rs](../../crates/runtime/src/printing/budget.rs): `MemoryBudget` (`6 MiB` en x86, `16 MiB` en x64, `32 MiB` caché de vista previa, piso OOM de `256 KiB`), `shrink_for_oom()`, `validate_surface` y `checked_rgba_bytes`.
- [bands.rs](../../crates/runtime/src/printing/bands.rs): `plan_regions` (partición 1D por franjas horizontales y cambio automático a bloques 2D cuando 16 filas completas exceden el presupuesto), `ReusableBandBuffer` con reserva falible `try_reserve_exact`, y `BandDeliveryTracker` que impide informar éxito parcial.
- [render.rs](../../crates/runtime/src/printing/render.rs):
  - `render_face_banded`: renderiza cada región con `PdfRenderConfig::use_print_quality(true)` y origen entero invariante entre franjas (`page_origin_x_px - ix0 as i32`), aplicando backpressure síncrono a `on_band`.
  - `render_face_preview`: genera una `PreviewRaster` acotada usando exactamente la geometría de `PrintPlan`.
  - `compose_vector_pdf`: compone hojas vectoriales reales con `FPDF_ImportNPagesToOne` (`tile_into_new_document`), respeta orden N-up/folletos, inserta páginas en blanco, aplica recortes de región (`set_crop`/`set_media`), elimina anotaciones cuando `include_annotations == false` y ajusta `MediaBox`/`CropBox` a los márgenes físicos y de encuadernación.
  - `render_plan_to_raster_files`: guarda `.png` compacto cuando la cara cabe en el presupuesto o transmite franjas 1D / bloques 2D directamente a un `.bmp` top-down de 32 bits mediante `Seek` sin alojar nunca el framebuffer completo en RAM.
- [snapshot.rs](../../crates/runtime/src/printing/snapshot.rs): `PrintSnapshot` (`DirectSource` con huella de archivo y `TemporaryCopy` con limpieza en `Drop`) y `cleanup_stale_print_dirs` para eliminar directorios huérfanos antiguos.
- [preview.rs](../../crates/runtime/src/printing/preview.rs): `PreviewCache` LRU acotado por bytes (`32 MiB`), `PreviewGeneration` atómico para descartar resultados obsoletos y `prioritized_preview_faces` (cara visible + 2 vecinas).
- [export.rs](../../crates/runtime/src/pdfium/export.rs) y [worker/](../../crates/runtime/src/worker/): consulta no bloqueante `PrintSourceInfo` (incluyendo permisos PDF `Full` / `LowQualityOnly` / `Denied`), `ExportPrintSnapshot` y `RenderPrintPreview` podado por generación en el planificador del worker de lectura.

### Escritorio, CLI y subproceso (`src/desktop/printing/`, `src/cli.rs`, `src/main.rs`)
- [jobs.rs](../../src/desktop/printing/jobs.rs): protocolo IPC JSON-lines con límites explícitos (`MAX_IPC_LINE_BYTES = 16 MiB`) y `PrintJobStatus`.
- [worker_main.rs](../../src/desktop/printing/worker_main.rs): punto de entrada `crabpdf --print-worker` y función compartida `execute_print_request` (usada tanto por el subproceso, la CLI y las pruebas simuladas).
- [supervisor.rs](../../src/desktop/printing/supervisor.rs): `SupervisedPrintJob` con gestión de ciclo de vida de proceso hijo (`process-wrap`), cancelación cooperativa + escalado a terminación si el hijo se bloquea, y limpieza garantizada en `Drop` al cerrar el lector.
- [windows.rs](../../src/desktop/printing/windows.rs): integración sobre `winprint 0.4.0` (`PrintCapabilities::fetch`, `PageImageableSize::try_fetch`, `PrintTicketBuilder`, `WinPdfPrinter`, `ImagePrinter`), detección de estado `PRINTER_ATTRIBUTE_WORK_OFFLINE` y generación de `PrintTicket` respetando `DriverDelegation`.
- [linux.rs](../../src/desktop/printing/linux.rs) y [macos.rs](../../src/desktop/printing/macos.rs): descubrimiento vía `lpstat`, análisis de capacidades reales vía `lpoptions -l`, envío directo de PDF o imágenes con `lp` (capturando el `job_id` del spooler CUPS), y cancelación selectiva mediante `cancel <job_id>`.
- [cli.rs](../../src/cli.rs) y [main.rs](../../src/main.rs): banderas `--print-worker`, `--print-to <IMPRESORA>`, `--print-to-default` y `--print-settings <OPCIONES>`.

### Interfaz de usuario (`src/ui/printing/`)
- [mod.rs](../../src/ui/printing/mod.rs): coordinación del diálogo `Imprimir`, debounce de 90 ms, invalidación por revisión del documento, perfiles guardados por impresora en `Preferences.print_profiles`, diálogo asíncrono «Guardar como PDF» y atajos `←`/`→`.
- [preview.rs](../../src/ui/printing/preview.rs): panel izquierdo con hoja física, navegación por caras, indicador `Anverso`/`Reverso`, zoom (`Ajustar`, `75 %`–`150 %`), superposición opcional de área no imprimible y márgenes efectivos, y franja de especificaciones.
- [settings.rs](../../src/ui/printing/settings.rs): panel derecho guiado por capacidades reales (deshabilita opciones declaradas `Unsupported`, muestra estado de impresora, perfiles por impresora, rangos, copias, color, papel, orientación, escala, doble cara, N-up/folletos y opciones avanzadas).
- [progress.rs](../../src/ui/printing/progress.rs): zona inferior con resumen de páginas/hojas, etiqueta del motor seleccionado, barra de progreso con estado explícito y botones `Cancelar` / `Imprimir`.

## 2. Funcionalidad diferida y decisiones explícitas

- **Sin nuevas dependencias Cargo:** se reutilizaron exclusivamente `winprint 0.4.0`, `pdfium-render 0.9.4`, `image 0.25`, `process-wrap 10.0.1`, `serde_json` y `rfd` ya presentes en `Cargo.lock`, evitando incrementar el tamaño del binario o introducir código `unsafe`.
- **Seguimiento en tiempo real del spooler Windows tras aceptación:** `winprint 0.4.0` entrega progreso por página/documento durante la escritura al spooler XPS/PDF pero no expone un `JOB_ID` numérico de Win32 `StartDocPrinter`; por ello Windows informa honestamente `AcceptedBySpooler` al completarse la entrega y documenta este límite en [PLATFORM_SUPPORT.md](PLATFORM_SUPPORT.md).
- **Preferencias embebidas del diccionario PDF `/ViewerPreferences` (`/PrintScaling`, `/Duplex`, `/PickTrayByPDFSize`):** `pdfium-render 0.9.4` no expone acceso seguro directo a las claves `/PrintScaling` o `/PrintPageRange` sin FFI `unsafe`; al mantener `unsafe_code = "forbid"`, la lectura automática de estas sugerencias queda documentada como mejora futura cuando `pdfium-render` las exponga de forma segura.
