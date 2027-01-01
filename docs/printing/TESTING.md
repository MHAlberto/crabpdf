# Estrategia y cobertura de pruebas — CrabPDF Print Engine (0.9.4)

Este documento describe la matriz de pruebas automatizadas, los generadores sintéticos reproducibles y los comandos exactos para validar el motor de impresión.

## 1. Cobertura implementada

### Pruebas unitarias integradas por crate (`cargo test --workspace`)
- **`crates/application/src/printing/`:**
  - Análisis y normalización de rangos, filtros par/impar, orden inverso y CLI `--print-settings`.
  - Geometría física, autorrotación, centrado y verificación de desbordamiento en `pt_to_px_checked`.
  - Imposición N-up, folletos y alternancia de margen de encuadernación.
  - Reconciliación de capacidades (`Supported` / `Unsupported` / `Unknown`) y `DriverDelegation`.
  - Perfiles por impresora en `Preferences` con fusión multi-ventana (`merge_over`).
- **`crates/runtime/src/printing/`:**
  - Presupuestos por plataforma (`6 MiB` x86 / `16 MiB` x64 / `32 MiB` vista previa) y cadena `shrink_for_oom`.
  - Partición 1D por franjas y 2D por bloques con cobertura exacta del 100 % sin huecos ni solapes.
  - `ReusableBandBuffer`, `BandDeliveryTracker` (rechazo de entregas incompletas o desordenadas), `PreviewCache` LRU, `PreviewGeneration`, `CancelToken` y limpieza de `PrintSnapshot`.
- **`src/desktop/printing/` y `src/ui/printing/`:**
  - Serialización/deserialización IPC acotada (`jobs.rs`) y validaciones de entrada de CLI (`src/cli.rs`).

### Suite de integración y propiedades (`tests/print_engine.rs`)

| Prueba | Tipo | Qué verifica |
| --- | --- | --- |
| `property_geometry_scaling_rotation_and_clipping_invariants` | Propiedades (siempre activa) | Barrido de A4/A3/A0/Carta × 6 tamaños de página × 5 modos de escala × autorrotación × centrado: sin NaN, sin desbordes fuera de casilla, exactitud de `Actual`/`Fit`/`ShrinkToFit`/`CustomPercent`. |
| `property_ranges_subsets_reverse_and_cli_parsing` | Propiedades (siempre activa) | Rechazo de rangos inválidos (`""`, `"0"`, `"5-2"`, `"1--3"`, `"abc"`, fuera de límites), partición exacta Par+Impar, orden inverso y parseo completo de `--print-settings`. |
| `property_booklet_imposition_exact_math_for_all_page_counts_1_to_32` | Propiedades (siempre activa) | Verificación matemática exacta de folletos saddle-stitch (encuadernación izquierda y derecha) para **todos los conteos `n = 1..=32`**, incluidos todos los no múltiplos de 4: biyección 1:1, 0 omitidas, 0 duplicadas y exactitud de rellenos en blanco. |
| `property_nup_all_layouts_orders_gutters_and_manual_duplex` | Propiedades (siempre activa) | 2/4/6/9/16 páginas por hoja × 4 órdenes de lectura, alternancia espejo de encuadernación en anverso/reverso, `DriverDelegation` y cobertura exacta de Dúplex manual Pasada 1 + Pasada 2. |
| `property_memory_budgets_bands_tiles_oom_backoff_and_delivery_tracker` | Propiedades (siempre activa) | A4/A3/A0/Carta × 150/300/600/1200 DPI × presupuestos x86 (4/6/8 MiB), x64 (16 MiB) y piso OOM (256 KiB): cobertura exacta del 100 %, respeto del presupuesto y rechazo de entregas parciales. |
| `property_job_state_machine_and_preview_cache_invariants` | Propiedades (siempre activa) | Matriz 11×11 de `PrintJobState` (inmutabilidad de estados terminales), expulsión LRU de `PreviewCache`, descarte de generaciones obsoletas y prefetch acotado `[i, i+1, i-1]`. |
| `stress_10000_page_print_plan_builds_cleanly_and_accurately` | Estrés (siempre activa) | Documento mixto A4/A4-H/Carta/A3 de **10 000 páginas** en modo Normal, 4-up dúplex (1 250 hojas) y Folleto (2 500 hojas / 5 000 caras). |
| `simulated_offline_ambiguous_fingerprint_and_hung_driver_cancellation` | Backend simulado (siempre activa) | Impresora desconectada (`Failed`), error ambiguo del controlador (verifica **exactamente 1 intento**, sin reintentos automáticos), cancelación previa en `Preparing`, detección de archivo modificado en disco (`fingerprint`), controlador bloqueado con cancelación asíncrona a mitad de envío, captura de `os_job_id` y borrado automático de `PrintSnapshot` en `Drop`. |
| `native_full_vs_1d_banded_and_2d_tiled_exact_pixel_equivalence` | Nativa PDFium 7881 (`--ignored`) | Compara renderizado de página completa contra franjas 1D (`512 KiB`) y bloques 2D (`256 KiB`) en documentos sintéticos con fórmulas matemáticas/vectores, transparencias alfa (`ca=0.45`) e imágenes embebidas de alta resolución. |
| `native_streaming_bmp_x86_budget_and_vector_imposition_annotations_crop` | Nativa PDFium 7881 (`--ignored`) | Composición vectorial real de folleto de 5 páginas, alternancia de anotaciones (`include_annotations` true/false con comprobación visual y de objeto), recorte de región, exportación streaming `.bmp` a 300 DPI bajo presupuesto x86 de `6 MiB` y rechazo limpio de ruta de destino inválida/sin permisos. |
| `native_scale_1_to_10000_pages_protected_and_real_os_capabilities` | Nativa PDFium 7881 (`--ignored`) | Genera y abre un PDF real de **10 000 páginas** en PDFium, renderiza vistas previas bajo demanda (pág. 1 y pág. 10 000), compone subconjunto vectorial `1,5000,10000`, verifica `protected-sample.pdf` y consulta capacidades reales en solo lectura de las impresoras del SO. |

## 2. Comandos de reproducción

### Pruebas del workspace (sin PDFium requerido)
```powershell
cargo fmt --all -- --check
cargo check --workspace --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
```

### Pruebas nativas con PDFium 7881 (Windows x64)
```powershell
$env:CRABPDF_DATA_DIR = Join-Path (Get-Location) 'artifacts\test-reader-data'
$env:RUST_READER_PDFIUM = (Resolve-Path 'native\pdfium.dll').Path
cargo test --locked --offline --test native_pdf -- --ignored --test-threads=1
cargo test --locked --offline --test print_engine -- --ignored --test-threads=1 --nocapture
```

### Verificación visual del diálogo de impresión (Light y Dark)
```powershell
$env:RUST_READER_PDFIUM = (Resolve-Path 'native\pdfium.dll').Path
cargo run --locked --offline --example print_dialog_smoke -- artifacts\print-ui
```

## 3. Resultados verificados de equivalencia visual (PDFium 7881, Windows x64)

Resultados reales registrados con `--nocapture` en `native_full_vs_1d_banded_and_2d_tiled_exact_pixel_equivalence`:

| Caso | Píxeles comparados | Píxeles distintos | Delta máximo (0–255) | Delta medio | Resultado |
| --- | --- | --- | --- | --- | --- |
| Cara 0: fórmulas matemáticas y líneas diagonales (franjas 1D, 512 KiB) | 2 174 960 | 913 (0.04 %) | 2 | 0.000207 | Aprobado (redondeo AA subpíxel en diagonal, 0 artefactos de costura) |
| Cara 1: cuadrícula con transparencias alfa `ca=0.45` (franjas 1D, 512 KiB) | 2 174 960 | **0** | **0** | **0.000000** | Aprobado (idéntico byte a byte) |
| Cara 2: imagen RGB embebida de alta resolución (franjas 1D, 512 KiB) | 2 174 960 | **0** | **0** | **0.000000** | Aprobado (idéntico byte a byte) |
| Pancarta ancha 5 000 × 625 px (bloques 2D, 256 KiB) | 3 125 000 | **0** | **0** | **0.000000** | Aprobado (idéntico byte a byte en costuras H y V) |

## 4. Casos aún pendientes de entorno físico o multiplataforma

- Impresión física en papel sobre impresoras reales (láser/inyección de tinta con dúplex de hardware y selección de bandeja física).
- Ejecución de `tests/print_engine.rs` y `linux.rs` / `macos.rs` contra un demonio CUPS activo en Linux y macOS reales.
- Compilación y ejecución nativa del paquete Windows x86 (`i686-pc-windows-msvc`).
