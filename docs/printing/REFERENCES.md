# Referencias técnicas y licencias — CrabPDF Print Engine (0.9.4)

CrabPDF es un proyecto con licencia **MIT** desarrollado de forma independiente en Rust. Las decisiones de arquitectura del motor de impresión `0.9.4` estudian el comportamiento público y los patrones de diseño de SumatraPDF y Chromium **sin copiar ni traducir literalmente código GPL ni código propietario**.

## 1. Proyectos de referencia estudiados

### SumatraPDF
- **Repositorio:** https://github.com/sumatrapdfreader/sumatrapdf
- **Licencia upstream:** GNU GPL v3 ([`COPYING`](https://github.com/sumatrapdfreader/sumatrapdf/blob/master/COPYING))
- **Revisión fijada de paridad del proyecto:** `3316ad49c5c24f6f78a3849a28eea04517baa833` (2026-10-13, registrada en `docs/parity/reference.json`)
- **Commit más reciente consultado para impresión:** `4f5db0905b56590cf046f2b6202286115a73bc97` (2027-01-01)
- **Área de referencia conceptual:** `src/shared/Print.cpp` / `src/Print.cpp`
- **Patrones estudiados e implementados independientemente en Rust:**
  - División de páginas en franjas/regiones para evitar picos de RAM en documentos grandes o a alta resolución, y recuperación reduciendo el tamaño de banda ante fallos de asignación antes de degradar DPI.
  - Geometría física clara entre tamaño de papel, área imprimible, escalado (`Actual`, `Fit`, `Shrink`, `Custom`), auto-rotación por orientación de página y centrado.
  - Rangos de páginas flexibles (intervalos, pares, impares, orden inverso), selección de bandeja (`bin`), dúplex y opciones equivalentes desde CLI (`--print-to`, `--print-to-default`, `--print-settings`).
  - Cancelación por hoja/banda y manejo defensivo de errores de controladores.

### Chromium (Google Chrome)
- **Repositorio:** https://github.com/chromium/chromium (espejo de `chromium.googlesource.com/chromium/src`)
- **Licencia upstream:** BSD-3-Clause ([`LICENSE`](https://chromium.googlesource.com/chromium/src/+/main/LICENSE))
- **Commit más reciente consultado:** `6da43c824c4ca82ec2cf450d6796d6508a0af46c` (2027-01-01)
- **Componentes estudiados:**
  - `printing/print_settings.h` (`PrintSettings`): separación estricta entre el modelo de configuración final del trabajo y las capacidades brutas del dispositivo.
  - `printing/backend/print_backend.h` (`PrinterSemanticCapsAndDefaults`): representación normalizada multiplataforma de capacidades reales del controlador (tamaños de papel, área imprimible, resoluciones, bandejas, color, dúplex, copias máximas, intercalado), distinguiendo soportado, no soportado y desconocido.
  - `chrome/browser/ui/webui/print_preview/` (`PrintPreviewUI`): vista previa reactiva con generaciones de solicitud, debounce ante cambios rápidos y descarte de respuestas obsoletas.
  - `chrome/browser/printing/print_backend_service_manager.{h,cc}` (`PrintBackendServiceManager`): aislamiento fuera del proceso principal para consultas y envíos al backend de impresión (en CrabPDF adaptado a un subproceso interno ligero `--print-worker`, sin infraestructura Mojo ni sandboxing completo del navegador).
  - `chrome/browser/printing/print_job_worker.{h,cc}` (`PrintJobWorker`): ciclo de vida desacoplado de preparación, renderizado, envío y cancelación.
  - `chrome/services/printing/pdf_nup_converter.{h,cc}` y `components/services/print_compositor/print_compositor_impl.{h,cc}` (`PdfNupConverter`, `PrintCompositor`): composición de múltiples páginas por hoja y preservación vectorial frente a rasterización alternativa cuando el dispositivo o las opciones lo exigen.

## 2. Bibliotecas Rust y nativas utilizadas directamente por CrabPDF Print Engine

| Componente | Versión bloqueada | Licencia | Uso en CrabPDF 0.9.4 |
| --- | --- | --- | --- |
| `pdfium-render` | `0.9.4` | MIT OR Apache-2.0 | Bindings seguros a PDFium (renderizado por regiones/franjas, `FPDF_PRINTING`, control de anotaciones, composición y lectura de dimensiones). |
| PDFium (`bblanchon/pdfium-binaries`) | `chromium/7881` | BSD-3-Clause (+ avisos de terceros en `licenses/`) | Motor nativo de renderizado y manipulación de páginas PDF. |
| `winprint` | `0.4.0` | BSD-3-Clause | Enumeración de impresoras Windows, `PrintCapabilities`, `PrintTicketBuilder`, `WinPdfPrinter` (Direct2D/XPS), `ImagePrinter` y progreso cancelable. |
| `image` | `0.25.10` | MIT OR Apache-2.0 | Codificación/decodificación de buffers de vista previa e imágenes rasterizadas cuando el modo de salida es rasterizado. |
| `serde` / `serde_json` / `toml` | `1.0.229` / `1.0.154` / `1.1.8` | MIT OR Apache-2.0 | Protocolo IPC JSON acotado del proceso auxiliar de impresión y perfiles por impresora en TOML. |
| `egui` / `eframe` | `0.36.2` | MIT OR Apache-2.0 | Interfaz de diálogo de impresión de dos paneles y renderizado de la vista previa reactiva. |
| CUPS CLI (`/usr/bin/lp`, `lpstat`, `lpoptions`, `cancel`) | Sistema operativo (Linux / macOS) | Apache-2.0 con excepción LLVM (OpenPrinting CUPS) | Consulta de colas y capacidades, envío de PDF/imágenes y cancelación por identificador de trabajo. |
