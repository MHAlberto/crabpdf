# Changelog

Todos los cambios relevantes de CrabPDF se documentan aquí y en `docs/releases/`.

## [0.9.4] — En preparación (`feature/0.9.4-print-engine`)

Modernización integral del motor de impresión (**CrabPDF Print Engine**) inspirada en las mejores decisiones técnicas de SumatraPDF y Chromium, implementada de forma independiente en Rust bajo licencia MIT y manteniendo `unsafe_code = "forbid"`.

### Arquitectura y motor de impresión
- **`PrintPlan` como fuente única de verdad (`crates/application/src/printing/`):** centraliza revisión del documento, selección/orden de páginas, geometría física en mm/pt (`f64`), área imprimible real, márgenes, margen de encuadernación, escala, autorrotación, copias, intercalado, dúplex, imposición física de caras y `DriverDelegation` (evita doble escalado, doble rotación o copias al cuadrado).
- **Capacidades reales de impresoras (`PrinterCapabilities`):** distingue explícitamente capacidades `Supported`, `Unsupported` y `Unknown` consultadas en Windows (`winprint 0.4.0`: `PrintCapabilities`, `PageImageableSize`, `PrintTicketBuilder`) y Linux/macOS (CUPS `lpstat` / `lpoptions`), sin inventar opciones inexistentes.
- **Renderizado incremental con memoria acotada (`crates/runtime/src/printing/`):**
  - Franjas horizontales 1D y cambio automático a bloques 2D para hojas extragrandes (A0 / OOM).
  - Presupuesto de buffer de salida de **6 MiB en x86** (rango 4–8 MiB) y **16 MiB en x64/macOS**, reutilización de buffer con `try_reserve_exact`, reducción de región ante OOM antes de tocar el DPI y streaming BMP directo a disco para altas resoluciones.
  - Seguimiento estricto `BandDeliveryTracker` que impide informar éxito parcial.
- **Impresión vectorial y rasterizada:** política `Auto` / `Vector` / `Raster` / `SavePdf`; envío directo del PDF sin reconstrucción ni archivos temporales (`VectorDirectPdf`), composición vectorial preservando fuentes y fórmulas matemáticas mediante Form XObjects (`VectorComposedPdf`), y rasterizado por franjas (`RasterBanded`).
- **Aislamiento mediante subproceso (`crabpdf --print-worker`):** instancia PDFium propia, snapshot consistente (`PrintSnapshot`) con verificación de huella `fingerprint`, IPC acotado JSON-lines, supervisión `SupervisedPrintJob`, limpieza de temporales huérfanos y cancelación cooperativa sin bloquear el lector (sin reintentos automáticos tras fallos ambiguos).
- **Impresión avanzada y científica:** 2, 4, 6, 9 y 16 páginas por hoja (4 órdenes), folletos saddle-stitch con relleno en blanco para totales no múltiplos de 4, márgenes personalizados, márgenes de encuadernación alternados en dúplex, dúplex manual (1.ª/2.ª pasada), impresión de región seleccionada, inclusión/exclusión de anotaciones, perfiles persistentes por impresora, **Guardar como PDF** e impresión headless por CLI (`--print-to`, `--print-to-default`, `--print-settings`).
- **Máquina de estados explícita (`PrintJobState`):** `Queued`, `Preparing`, `Rendering`, `Submitting`, `AcceptedBySpooler`, `Printing`, `Completed`, `Cancelling`, `Cancelled`, `Failed`, `Unknown`.

### Interfaz de impresión y vista previa reactiva
- **Nuevo diálogo egui de dos paneles (`src/ui/printing/`):** panel izquierdo con vista previa física bajo demanda (navegación `←`/`→`, zoom, indicador Anverso/Reverso, guías de área no imprimible y márgenes efectivos), panel derecho guiado por capacidades reales y barra inferior con conteo de páginas/hojas, motor activo, barra de progreso y cancelación. Respeta los tokens de `src/ui/theme.rs` en temas claro y oscuro.
- **Vista previa reactiva acotada (`32 MiB` LRU):** debounce de 90 ms, generaciones monotónicas `PreviewGeneration` que descartan respuestas obsoletas y prefetch acotado a la cara visible y 2 vecinas.

### Pruebas, benchmarks y documentación
- Suite `tests/print_engine.rs` con pruebas de propiedades, transportes simulados (impresora sin conexión, controlador bloqueado, cancelación, huella alterada, disco sin permisos), prueba de estrés de 10 000 páginas y verificación nativa PDFium 7881 (equivalencia visual página completa vs franjas 1D y bloques 2D).
- Benchmarks reproducibles `--release` (`examples/print_benchmark.rs`) y recorrido visual del diálogo (`examples/print_dialog_smoke.rs`).
- Documentación técnica completa en `docs/printing/` (`AUDIT.md`, `REFERENCES.md`, `ARCHITECTURE.md`, `IMPLEMENTATION.md`, `MEMORY_MODEL.md`, `PLATFORM_SUPPORT.md`, `BENCHMARKS.md`, `TESTING.md`).

## Versiones anteriores

- **[0.9.3]** — Recorte nativo de imágenes del PDF y rediseño integral de las 8 extensiones oficiales ([notas](docs/releases/v0.9.3.md)).
- **[0.9.2]** — Mejoras de estabilidad y empaquetado ([notas](docs/releases/v0.9.2.md)).
- **[0.8.7]** — Organizar/Editar PDF y traslado de pestañas ([notas](docs/releases/v0.8.7.md)).
- **[0.8.6]** — Verificación SHA-256 en streaming y protección de perfiles ([notas](docs/releases/v0.8.6.md)).
- **[0.8.5]** — Instancia única por perfil y turnos de búsqueda ([notas](docs/releases/v0.8.5.md)).
- **[0.8.0–0.8.2]** — Base de extensiones y herramientas de lectura ([notas 0.8.2](docs/releases/v0.8.2.md)).
