# Auditoría del sistema de impresión de CrabPDF (base 0.9.3)

**Fecha de auditoría:** 1 de enero de 2027  
**Rama:** `feature/0.9.4-print-engine`  
**Versión base inspeccionada:** CrabPDF `0.9.3` (commit `38e8888`)

## 1. Inventario del subsistema actual

| Componente | Archivo | Responsabilidad actual |
| --- | --- | --- |
| Rangos de páginas | `crates/application/src/printing.rs` | Normaliza y fusiona rangos `1-based` en una cadena (`"2-6,9"`). No soporta pares/impares, orden inverso, copias, N-up ni folletos. |
| Exportación PDFium | `crates/runtime/src/pdfium/export.rs` | `PdfiumEngine::prepare_print` refresca marcas, comprueba únicamente `can_print_high_quality()`, crea un PDF temporal nuevo en memoria con `copy_pages_from_document` y lo guarda completo en disco. |
| Render PDFium | `crates/runtime/src/pdfium/render.rs` | Renderiza páginas y tiles de pantalla (`<= 1024×1024` px). No tiene ruta de franjas de impresión con `FPDF_PRINTING` ni presupuesto de buffer en bytes. |
| Worker de lectura | `crates/runtime/src/worker/{mod,renderer,scheduler}.rs` | Ejecuta `Command::PreparePrint` en el único hilo dueño de PDFium dentro de la cola `control` de máxima prioridad. |
| Adaptador de SO | `src/desktop/printing.rs` | En Windows usa `winprint 0.4.0` (`WinPdfPrinter` con `override_render_dpi(300, 300)` y un único delta XML `psk:PageScaling`). En Unix llama a `/usr/bin/lpstat -e` y `/usr/bin/lp -o print-scaling=...` descartando `stdout`/`stderr`. |
| Diálogo egui | `src/ui/printing.rs` | Ventana sencilla de 470 px con impresora, Todas/Actual/Personalizar y Tamaño real/Ajustar. Sin vista previa, sin capacidades reales, sin opciones avanzadas ni progreso detallado. |

## 2. Hallazgos y diagnóstico técnico

### 2.1 Cuellos de botella
- **Serialización en el worker de lectura:** `Command::PreparePrint` se encola en `Pending::control` (`crates/runtime/src/worker/scheduler.rs`), bloqueando todo renderizado interactivo de páginas, búsqueda, extracción de texto y navegación mientras PDFium copia y serializa todas las páginas seleccionadas.
- **Ausencia de vista previa y planificación unificada:** El usuario no puede verificar orientación, márgenes, escala ni distribución antes de enviar a la cola del sistema; cada parámetro se traducía ad hoc entre `src/ui/printing.rs` y `src/desktop/printing.rs`.
- **Sondeo y timeouts rígidos:** En Unix `submit` sondea `try_wait()` cada `25 ms` con timeout fijo de `45 s`; en Windows fija `300 DPI` y `180 s` independientemente de las capacidades reales de la impresora o el tamaño del trabajo.

### 2.2 Asignaciones innecesarias de memoria
- **Reconstrucción completa del PDF para imprimir:** `prepare_print` siempre instancia un `PdfDocument` nuevo y copia todas las páginas antes de escribir `CrabPDF.pdf`, incluso cuando se imprime el documento íntegro sin transformaciones ni marcas locales.
- **Sin renderizado incremental por franjas:** En modo rasterizado o bajo controladores complejos, no existe particionado horizontal en franjas ni particionado 2D para planos grandes (A3/A0) acotado a `4–8 MiB` (x86) o `16 MiB` (x64) con reutilización de buffers.
- **Sin caché LRU acotada de vista previa:** Al no existir vista previa, tampoco había presupuesto dedicado (objetivo inicial: `32 MiB`) ni invalidación por generación o revisión del documento.

### 2.3 Bloqueos del worker de lectura
- Una preparación de impresión de 500–10 000 páginas acapara el hilo `pdf-renderer` de forma ininterrumpida, impidiendo que la UI renderice nuevas páginas o responda a cambios de pestaña.
- No existe aislamiento en proceso auxiliar para la preparación/renderizado/envío de trabajos de impresión.

### 2.4 Duplicación de documentos
- Siempre se escribe un archivo temporal completo en `<data>/print/<hex>/CrabPDF.pdf`.
- Si el proceso se cierra de forma inesperada, `Drop` de `TemporaryPdf` no se ejecuta y no existe barrido de directorios huérfanos en `<data>/print/`.

### 2.5 Problemas de concurrencia
- El diálogo no fija un `PrintPlan` inmutable ligado a `(DocumentId, content_revision)`: cambios posteriores de anotaciones o recargas pueden desincronizar lo que el usuario vio respecto a lo que se prepara.
- Al ejecutarse `WinPdfPrinter` en un hilo del mismo proceso que el lector, un bloqueo o fallo severo del controlador COM/Direct2D/spooler de terceros afecta al proceso principal del lector.
- El cierre del lector mientras un trabajo está activo no coordina la cancelación del proceso o hilo de envío.

### 2.6 Deficiencias de cancelación
- `Command::PreparePrint` **no recibe** ningún token de cancelación (`AtomicBool`): pulsar «Cancelar trabajo» durante `Job::Preparing` solo marca una bandera local y deja que el worker termine de copiar y escribir el PDF entero antes de descartarlo.
- En Unix, `lp` se ejecuta con `stdout`/`stderr` redirigidos a `/dev/null`, por lo que se pierde el `request id` devuelto por CUPS y no es posible ejecutar `cancel <job-id>` una vez aceptado por el spooler.
- No existe máquina de estados explícita que diferencie `Queued`, `Preparing`, `Rendering`, `Submitting`, `AcceptedBySpooler`, `Printing`, `Cancelling`, `Cancelled`, `Completed`, `Failed` y `Unknown`.

### 2.7 Compatibilidad con controladores
- **Capacidades ignoradas:** No se consulta `PrintCapabilities` en Windows ni `lpoptions -l` / `lpstat -p` en CUPS. El usuario no ve los tamaños de papel, áreas imprimibles, bandejas, resoluciones, dúplex, color o límite de copias reales del dispositivo.
- **DPI forzado a 300:** `WinPdfPrinter::override_render_dpi(300, 300)` ignora impresoras de 203, 600 o 1200 DPI.
- **Permisos PDF restrictivos:** `export.rs` exige `can_print_high_quality()` y rechaza documentos que permiten impresión estándar (`can_print_low_quality()`), sin informar claramente la restricción ni ofrecer ruta adecuada cuando los permisos la admiten.
- **Riesgo de doble transformación:** Al faltar un `PrintPlan` centralizado, cualquier escalado, rotación, copia o N-up aplicado en composición PDF podría volver a aplicarse en el `PrintTicket` o en opciones `-o` de CUPS.

### 2.8 Errores silenciosos
- `lp` silencia `stderr`, ocultando errores específicos de CUPS (cola detenida, opción rechazada, archivo demasiado grande, sin papel).
- `TemporaryPdf::drop` ignora fallos de borrado sin limpieza de artefactos huérfanos en arranques posteriores.
- Fallos de `PrintTicketBuilder::merge` en controladores con esquemas incompletos abortan toda la impresión en lugar de degradar de forma explícita y controlada según las capacidades reales consultadas.

### 2.9 Posibles regresiones a proteger
- `tests/architecture.rs` fija el grafo de dependencias de `crabpdf-core`, `crabpdf-application` y `crabpdf-runtime`, y prohíbe importaciones de I/O, hilos, procesos, egui o PDFium dentro de `core` y `application`.
- `unsafe_code = "forbid"` en todo el workspace.
- Compatibilidad de `crabpdf_application::printing::pages` y las pruebas nativas existentes en `tests/native_pdf.rs`.
- Persistencia TOML y fusión multi-ventana (`Preferences::merge_over`) para perfiles por impresora.

### 2.10 Dependencias existentes reutilizables (cero dependencias nuevas necesarias)
- `winprint 0.4.0` (BSD-3-Clause): ya incluye `PrintCapabilities::fetch`, `PrintTicketBuilder`, `WinPdfPrinter`, `XpsPrinter`, `ImagePrinter`, `PrintProgress` y `PrinterDevice` sin añadir `unsafe` al código propio de CrabPDF.
- `pdfium-render 0.9.4` (MIT OR Apache-2.0): ya expone `PdfRenderConfig::use_print_quality(true)`, `render_annotations(bool)`, `render_form_data(bool)`, `use_grayscale_rendering(bool)`, `set_origin`, `PdfBitmap::empty`, `tile_into_new_document` y `boundaries_mut()`.
- `image 0.25.10` (MIT OR Apache-2.0): ya disponible en `crabpdf` y `crabpdf-runtime` para vista previa y exportación rasterizada por páginas/franjas cuando se solicita impresión como imagen.
- `serde`, `serde_json`, `toml`, `sha2`, `crc32fast`, `getrandom`, `process-wrap`, `rfd`, `egui`/`eframe`: cubren IPC estructurado acotado, perfiles por impresora, guardado como PDF y supervisión del subproceso auxiliar de impresión.

## 3. Conclusión de arquitectura para 0.9.4

La modernización en `0.9.4` introduce **CrabPDF Print Engine** respetando la separación estricta del workspace:

1. **`crates/application/src/printing/` (puro, sin I/O ni GUI):** configuración, capacidades normalizadas (`CapabilitySupport`), rangos avanzados, geometría física en milímetros/puntos con doble precisión, imposición vectorial (N-up 2/4/6/9/16, folletos con páginas en blanco y orden saddle-stitch, márgenes de encuadernación alternados) y `PrintPlan` como fuente única de verdad con responsabilidades explícitas (host vs controlador) para eliminar dobles transformaciones.
2. **`crates/runtime/src/printing/` (PDFium y buffers acotados):** motor de franjas horizontales y mosaicos 2D con presupuestos `4–8 MiB` (x86) / `16 MiB` (x64), reutilización de buffers, reducción progresiva de región ante fallos recuperables, composición vectorial/rasterizada de hojas desde `PrintPlan`, caché LRU de vista previa (`32 MiB`) por generaciones, cancelación cooperativa y snapshots consistentes.
3. **`src/desktop/printing/` (supervisión, proceso auxiliar e integraciones OS):** máquina de estados explícita (`Queued`..`Unknown`), subproceso interno `--print-worker` con protocolo IPC JSON acotado para aislar PDFium y los controladores de impresión del proceso lector, adaptadores reales Windows (`winprint` `PrintCapabilities` + `PrintTicket` + `WinPdfPrinter`/`ImagePrinter`) y Unix/CUPS (`lpstat`/`lpoptions`/`lp`/`cancel` con captura de `job_id`), perfiles persistentes por impresora, guardado como PDF e impresión por CLI.
4. **`src/ui/printing/` (interfaz egui reactiva):** diálogo profesional de dos columnas con vista previa interactiva en vivo de hojas físicas (márgenes, área no imprimible, anverso/reverso, N-up/folleto, zoom), controles dinámicos gobernados por las capacidades reales de la impresora y barra inferior de estado, progreso y cancelación.
