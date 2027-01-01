# Arquitectura — CrabPDF Print Engine (0.9.4)

El **CrabPDF Print Engine** moderniza integralmente la impresión de CrabPDF manteniendo intactas las garantías de arquitectura del proyecto (`unsafe_code = "forbid"`, licencia MIT, cero dependencias nuevas de red o motores web, separación estricta entre dominio, runtime y escritorio).

## 1. Separación de capas y fronteras de crate

El subsistema respeta estrictamente el grafo acíclico validado por [tests/architecture.rs](../../tests/architecture.rs):

```mermaid
flowchart TB
    UI["src/ui/printing/\n(Diálogo egui 2 paneles, debounce, preview LRU)"]
    DESK["src/desktop/printing/\n(Supervisor IPC, --print-worker, adaptadores SO, CLI)"]
    APP["crates/application/src/printing/\n(PrintPlan, PrinterCapabilities, geometría, imposición, estados)"]
    RT["crates/runtime/src/printing/\n(Banded renderer, vector compositor, snapshot, cancel, preview cache)"]
    CORE["crates/core/src/\n(DocumentId, PageSize, Bounds, ReaderError)"]

    UI --> DESK
    UI --> APP
    UI --> RT
    DESK --> APP
    DESK --> RT
    RT --> APP
    RT --> CORE
    APP --> CORE
```

| Capa | Ruta | Responsabilidades | Restricciones |
| --- | --- | --- | --- |
| **Dominio puro** | `crates/application/src/printing/` | `PrintSettings`, `PrinterCapabilities`, `PrintPlan`, rangos, geometría física (mm/pt), imposición N-up/folletos/dúplex manual, perfiles por impresora, máquina de estados `PrintJobState`, analizador CLI `--print-settings`. | Sin I/O, sin hilos, sin egui, sin PDFium (`tests/architecture.rs`). |
| **Motor runtime** | `crates/runtime/src/printing/` | Renderizado incremental por franjas 1D / bloques 2D con PDFium (`FPDF_PRINTING`), composición vectorial (`FPDF_ImportNPagesToOne`), presupuestos de memoria (`MemoryBudget`), `PrintSnapshot` + limpieza de huérfanos, `CancelToken`, caché LRU de vista previa (`32 MiB`) con generaciones. | Un único propietario de PDFium por instancia; cero paralelismo sobre handles compartidos. |
| **Escritorio y procesos** | `src/desktop/printing/` | Descubrimiento y capacidades reales del SO (Windows PrintCapabilities/PrintTicket, CUPS/IPP en Linux y macOS), subproceso aislado `crabpdf --print-worker`, protocolo IPC acotado JSON-lines, `SupervisedPrintJob`, trait `PrintTransport` para pruebas simuladas, impresión headless por CLI. | Aislamiento de procesos (no es sandbox de seguridad del SO). |
| **Interfaz egui** | `src/ui/printing/` | Diálogo de dos paneles (izquierda: hoja física reactiva con márgenes/área imprimible/zoom; derecha: controles guiados por capacidades reales), barra inferior con contadores, motor activo, progreso y cancelación. | Reutiliza `src/ui/theme.rs`, temas claro/oscuro, atajos de teclado y traducciones existentes. |

## 2. `PrintPlan`: fuente única de verdad

`PrintPlan` ([crates/application/src/printing/plan.rs](../../crates/application/src/printing/plan.rs)) congela en una estructura inmutable y serializable **todo** lo necesario para previsualizar y ejecutar el trabajo:

1. **Identidad del documento:** `document_id` y `document_revision`. Cualquier edición, anotación o cambio de pestaña invalida el plan y descarta automáticamente vistas previas obsoletas.
2. **Selección y orden:** páginas seleccionadas (`All`, `Current`, intervalos `Custom`, `SelectedRegion`), filtro (`All`, `Odd`, `Even`) y orden inverso.
3. **Geometría física exacta (`f64` mm/pt):** tamaño de papel resuelto, orientación de hoja, área imprimible física del hardware (`printable_rect_mm`), márgenes efectivos y margen de encuadernación (`BindingGutterMm`) con alternancia automática en anverso/reverso.
4. **Imposición física (`Vec<PhysicalSheet>`):** cada hoja física tiene `front: SheetFace` y `back: Option<SheetFace>`. Cada cara contiene `slots: Vec<SlotAssignment>` con su `PagePlacementTransform` exacto (`source_crop`, `rotation_deg`, `scale`, `dest_rect_pt`, `clip_rect_pt`) y casillas explícitas `None` para páginas en blanco (p. ej. folletos cuyo total no es múltiplo de 4).
5. **Política de backend y `DriverDelegation`:** determina de forma determinista el backend (`VectorDirectPdf`, `VectorComposedPdf`, `RasterBanded`, `SavePdf`) y registra qué transformaciones ya aplicó CrabPDF (`scaling_in_host`, `rotation_in_host`, `nup_in_host`, `copies_in_driver`, `duplex_in_driver`, `color_in_driver`) para **impedir doble escalado, doble rotación, doble N-up o copias al cuadrado**.

Tanto la vista previa reactiva (`render_face_preview`) como el motor de composición (`compose_vector_pdf`) y el rasterizador por franjas (`render_face_banded`) consumen **exactamente el mismo `PrintPlan`**.

## 3. Política de selección de backend (Vectorial vs Rasterizado)

- **`SavePdf`:** cuando el destino es el objetivo virtual «Guardar como PDF», compone un PDF vectorial limpio respetando rangos, imposición, márgenes, encuadernación, recorte y preferencia de anotaciones.
- **`VectorDirectPdf`:** seleccionado en modo `Auto` o `Vector` cuando el controlador admite PDF nativo, el origen es un PDF nativo sin marcas sin guardar y no se requieren transformaciones de página en el host (sin N-up, sin folleto, sin recorte, sin márgenes personalizados, sin supresión de anotaciones). Evita reconstruir el documento y escribe **0 bytes temporales**.
- **`VectorComposedPdf`:** seleccionado cuando se requiere imposición (N-up 2/4/6/9/16, folleto), recorte de región, márgenes/encuadernación personalizados, orden inverso/subconjuntos o eliminación de anotaciones, preservando texto, fuentes, fórmulas LaTeX y gráficos vectoriales mediante Form XObjects nativos de PDFium (`FPDF_ImportNPagesToOne`).
- **`RasterBanded`:** seleccionado cuando el usuario activa «Imprimir como imagen», solicita explícitamente `BackendPolicy::Raster`, o la impresora no admite entrada PDF directa. Usa el renderizado incremental por franjas/bloques con memoria acotada.

## 4. Aislamiento mediante proceso dedicado (`--print-worker`)

Un fallo o bloqueo de un controlador de impresora nunca debe congelar ni derribar el lector.

```mermaid
sequenceDiagram
    participant UI as Lector (egui UI)
    participant RW as Worker de lectura
    participant SUP as SupervisedPrintJob
    participant PW as Subproceso (--print-worker)
    participant OS as Spooler del SO

    UI->>RW: PrintSourceInfo / RenderPrintPreview (cancelable)
    RW-->>UI: Metadatos / PreviewRaster (LRU 32 MiB)
    Note over UI: Usuario pulsa Imprimir
    alt Con marcas sin guardar o no-PDF
        UI->>RW: ExportPrintSnapshot (copia consistente)
        RW-->>UI: Snapshot listo
    end
    UI->>SUP: Spawn crabpdf --print-worker
    SUP->>PW: stdin JSON-line: WorkerStartRequest
    PW->>PW: bind_pdfium() propio + verificación fingerprint
    PW->>PW: VectorDirectPdf / compose_vector_pdf / render_plan_to_raster_files
    PW->>OS: Envío al spooler (winprint / lp)
    PW-->>SUP: stdout JSON-lines: State, Progress, OsJobId, Metrics, Finished
    SUP-->>UI: Actualización no bloqueante
```

- **Aislamiento de procesos vs sandboxing:** `--print-worker` proporciona **aislamiento de procesos y memoria** (instancia PDFium propia, terminación limpia al cancelar o cerrar el lector mediante `process-wrap` Job Object / process group, y limpieza de carpetas temporales). **No** se afirma que exista un sandbox de seguridad a nivel de kernel (AppContainer / seccomp / Seatbelt).
- **Consistencia de instantánea:** si el documento tiene anotaciones sin guardar o es un formato importado (EPUB/DjVu/CBZ), el worker exporta un `PrintSnapshot::TemporaryCopy` antes de lanzar `--print-worker`. Para PDFs nativos sin cambios pendientes se usa `PrintSnapshot::DirectSource` acompañado de su huella `fingerprint`, de modo que si el archivo cambia en disco antes de imprimir el trabajo se detiene con error explícito en lugar de enviar datos inconsistentes.
- **Sin reintentos automáticos tras fallos ambiguos:** si el controlador falla durante el envío, el motor informa `Failed` exactamente una vez y nunca reenvía automáticamente un trabajo que ya pudo haber producido hojas físicas.

## 5. Máquina de estados explícita (`PrintJobState`)

Estados modelados en `crates/application/src/printing/plan.rs`:

`Queued` → `Preparing` → `Rendering` → `Submitting` → `AcceptedBySpooler` / `Printing` → `Completed`, más `Cancelling` → `Cancelled`, `Failed` y `Unknown`.

- Los estados terminales (`Completed`, `AcceptedBySpooler`, `Cancelled`, `Failed`) son inmutables frente a transiciones hacia otros estados.
- Se distingue explícitamente **aceptado por el spooler** (`AcceptedBySpooler`, cuando el SO confirma la recepción del trabajo y entrega su identificador) de **impresión físicamente confirmada** (`Completed`, reservado para «Guardar como PDF» o confirmaciones verificables del subsistema).
- La cancelación se propaga en cadena: `CancelToken` (preparación y renderizado), comando `Cancel` por `stdin` al subproceso, `cancel_os_job(os_job_id)` en la cola del SO (cuando existe `os_job_id` propio; nunca toca trabajos ajenos) y terminación controlada del subproceso tras un tiempo de espera acotado.
