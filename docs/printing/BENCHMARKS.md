# Benchmarks — CrabPDF Print Engine (0.9.4)

Este informe recoge **únicamente mediciones reales y reproducibles** ejecutadas en compilación `--release` (`opt-level = 3`, `lto = "thin"`) sobre hardware local, separando explícitamente las mediciones automatizadas de las comparativas pendientes con impresora física.

## 1. Entorno y metodología

- **CPU:** Intel Core i5-9400 @ 2.90 GHz (6 núcleos)
- **Memoria RAM:** 15.9 GiB
- **Sistema operativo:** Microsoft Windows 10 x64 (`NT 10.0.19045.0`)
- **Compilador:** `rustc 1.96.0 (ac68faa20 2026-05-25)`
- **Motor PDF nativo:** PDFium build `7881` x64 (`native/pdfium.dll`, verificado por SHA-256)
- **Comando de reproducción:**
  ```powershell
  $env:RUST_READER_PDFIUM = (Resolve-Path 'native\pdfium.dll').Path
  cargo run --release --locked --offline --example print_benchmark
  ```
- **Regla de seguridad:** todas las consultas de impresoras son estrictamente de solo lectura; ningún benchmark automatizado envió hojas a una impresora física.

## 2. Latencia de `PrintPlan::build` (1 a 10 000 páginas)

| Páginas | Plan Normal (1-up) | 4 páginas/hoja + Dúplex | Folleto saddle-stitch |
| ---: | ---: | ---: | ---: |
| 1 | 0.09 ms (1 cara) | 0.00 ms (1 hoja) | 0.00 ms (1 hoja) |
| 10 | 0.02 ms (10 caras) | 0.00 ms (2 hojas) | 0.02 ms (3 hojas) |
| 100 | 0.12 ms (100 caras) | 0.04 ms (13 hojas) | 0.03 ms (25 hojas) |
| 500 | 0.28 ms (500 caras) | 0.12 ms (63 hojas) | 0.14 ms (125 hojas) |
| 1 000 | 0.59 ms (1 000 caras) | 0.19 ms (125 hojas) | 0.23 ms (250 hojas) |
| **10 000** | **4.34 ms** (10 000 caras) | **1.92 ms** (1 250 hojas) | **2.07 ms** (2 500 hojas) |

## 3. Vista previa reactiva (760 px) y caché LRU de 32 MiB

| Páginas del PDF | Apertura + metadatos (`open` + `print_source_info`) | Primera vista previa (760 px, ~1 594 KiB) | Acierto en `PreviewCache` |
| ---: | ---: | ---: | ---: |
| 10 | 8.24 ms | 7.16 ms | 0.10 µs |
| 100 | 10.10 ms | 3.84 ms | 0.10 µs |
| 1 000 | 23.85 ms | 4.92 ms | 0.10 µs |
| **10 000** | **175.71 ms** | **3.81 ms** | **0.10 µs** |

La latencia de primera vista previa permanece constante en **3.8–7.2 ms** independientemente de si el documento tiene 10 o 10 000 páginas, porque el motor renderiza únicamente la cara visible bajo demanda sin rasterizar el libro completo.

## 4. Comparativa directa: CrabPDF 0.9.3 vs CrabPDF 0.9.4 (preparación y temporales)

En CrabPDF 0.9.3, `PdfiumEngine::prepare_print` reconstruía y copiaba todas las páginas seleccionadas a un PDF temporal nuevo en cada impresión (bloqueando además el worker de lectura). En CrabPDF 0.9.4, la ruta `VectorDirectPdf` envía el documento nativo sin reconstrucción (`0.0 KiB` temporales) y `VectorComposedPdf` compone imposiciones vectoriales reales en un subproceso aislado.

| Documento sintético | Tamaño original | 0.9.3 `prepare_print` (tiempo / temporal) | 0.9.4 `VectorDirectPdf` (tiempo / temporal) | 0.9.4 `VectorComposedPdf` 4-up (tiempo / temporal) |
| ---: | ---: | ---: | ---: | ---: |
| 10 páginas | 5.0 KiB | 90.81 ms / 4.9 KiB | **0.30 ms / 0.0 KiB** | 16.04 ms / 7.0 KiB (3 caras) |
| 100 páginas | 48.0 KiB | 11.52 ms / 44.9 KiB | **0.15 ms / 0.0 KiB** | 96.69 ms / 60.7 KiB (25 caras) |
| 500 páginas | 240.3 KiB | 101.30 ms / 223.9 KiB | **0.17 ms / 0.0 KiB** | 283.28 ms / 303.6 KiB (125 caras) |

En un documento nativo de 500 páginas sin transformaciones de imposición, **0.9.4 reduce el tiempo de preparación de 101.30 ms a 0.17 ms (~595× menos) y elimina el 100 % de los archivos temporales**.

## 5. Rasterizado incremental con memoria acotada (A4 a 150, 300 y 600 DPI)

| Configuración | Superficie (px) | Framebuffer completo sin franjas | Pico real de buffer | Franjas / 2D | Tiempo de renderizado |
| --- | --- | ---: | ---: | --- | ---: |
| A4 @ 150 DPI · presupuesto x86 (`6 MiB`) | 1 240 × 1 754 | 8.30 MiB | **6.00 MiB** | 2 franjas (`2d=false`) | 10.39 ms |
| A4 @ 150 DPI · presupuesto x64 (`16 MiB`) | 1 240 × 1 754 | 8.30 MiB | **8.30 MiB** | 1 franja (`2d=false`) | 9.86 ms |
| A4 @ 300 DPI · presupuesto x86 (`6 MiB`) | 2 480 × 3 508 | 33.19 MiB | **6.00 MiB** (**5.5× menos**) | 6 franjas (`2d=false`) | 29.31 ms |
| A4 @ 300 DPI · presupuesto x64 (`16 MiB`) | 2 480 × 3 508 | 33.19 MiB | **16.00 MiB** (**2.1× menos**) | 3 franjas (`2d=false`) | 32.30 ms |
| A4 @ 600 DPI · presupuesto x86 (`6 MiB`) | 4 961 × 7 016 | 132.78 MiB | **6.00 MiB** (**22.1× menos**) | 23 franjas (`2d=false`) | 125.82 ms |
| A4 @ 600 DPI · presupuesto x64 (`16 MiB`) | 4 961 × 7 016 | 132.78 MiB | **15.99 MiB** (**8.3× menos**) | 9 franjas (`2d=false`) | 122.68 ms |
| Exportación streaming BMP A4 @ 300 DPI (`x86 6 MiB`) | 2 480 × 3 508 | 33.19 MiB en disco | **6.00 MiB** en heap | 6 franjas | 60.24 ms |

## 6. Descubrimiento y consulta de capacidades reales en Windows 10 x64

- `discover_printers()` (9 destinos instalados + objetivo virtual Guardar como PDF): **25.03 ms**.
- Latencia real medida por controlador al consultar `PrintCapabilities` + `PageImageableSize`:
  - `OneNote for Windows 10`: **66.85 ms** (2 papeles, 1 DPI, 1 bandeja)
  - `OneNote (Desktop)`: **108.64 ms** (10 papeles, 2 DPI)
  - `Microsoft Print to PDF`: **205.15 ms** (10 papeles, 1 DPI)
  - `Microsoft XPS Document Writer`: **234.20 ms** (48 papeles, 1 DPI, 1 bandeja)
  - `RustDesk Printer`: **237.65 ms** (48 papeles, dúplex largo/corto `Supported`)
  - `Fax`: **390.37 ms** (46 papeles, color `Unsupported`)
  - `L6270 Series(Network)`: **412.23 ms** (15 papeles, 2 DPI, dúplex largo/corto `Supported`)
  - **`EPSON L6270 Series` (IPP de red en reposo/sin respuesta):** **48 829.69 ms (48.8 segundos)**.

> **Hallazgo clave de ingeniería:** la medición sobre una impresora IPP real en red demostró que consultar `PrintCapabilities` en Windows puede tardar casi 50 segundos si el dispositivo está en reposo. Al ejecutarse de forma completamente asíncrona en hilos dedicados (`crabpdf-printers` y `crabpdf-printer-caps`) y mostrar resultados en segundo plano, **la apertura del diálogo permanece no bloqueante (~25 ms de descubrimiento inicial) incluso frente a controladores IPP lentos**.

## 7. Comparación frente a los objetivos de ingeniería (Sección 17)

| Métrica | Objetivo inicial | Resultado medido (Windows x64, `--release`) | Estado |
| --- | --- | --- | --- |
| Descubrimiento inicial / apertura no bloqueante | < 200 ms | 25.03 ms descubrimiento + 0.09–4.34 ms plan | Cumplido |
| Primera vista previa sencilla | < 500 ms | **3.81–7.16 ms** (incluso en 10 000 páginas) | Cumplido |
| Caché de vista previa | 32 MiB | 32 MiB LRU estricto (`PreviewCache`) | Cumplido |
| Buffer rasterizado x64 | 16 MiB | **15.99–16.00 MiB** medidos a 600 DPI | Cumplido |
| Buffer rasterizado x86 | 4–8 MiB | **6.00 MiB** medidos a 300 y 600 DPI | Cumplido |
| Documento de estrés | 10 000 páginas | Plan 4.34 ms, 1.ª vista previa 3.81 ms | Cumplido |
| Bloqueos del lector durante impresión | Ninguno | Subproceso `--print-worker` + consultas asíncronas | Cumplido en pruebas locales |

## 8. Benchmarks pendientes con impresora física y comparativa externa

En este equipo no se dispone de SumatraPDF instalado y, aunque Google Chrome (`159.0.8154.113`) está presente, no se enviaron trabajos físicos a papel para no consumir tinta ni papel del usuario. Por tanto, **no se publican ni estiman cifras comparativas frente a SumatraPDF o Google Chrome** hasta ejecutar una sesión controlada compartiendo:

1. El mismo documento PDF multipágina y científico.
2. La misma impresora física o cola de spooling controlada (midiendo por separado RSS del lector, RSS del proceso de impresión, RSS de `spoolsv.exe`, tiempo hasta primera hoja en salida y tamaño del trabajo en spooler).
3. La misma resolución DPI, papel, escala y modo vectorial/imagen en CrabPDF 0.9.3, CrabPDF 0.9.4, SumatraPDF y Google Chrome.
