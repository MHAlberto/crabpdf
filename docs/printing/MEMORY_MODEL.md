# Modelo de memoria — CrabPDF Print Engine (0.9.4)

El motor de impresión acota explícitamente los buffers de salida y las cachés de vista previa para que el lector siga siendo ligero incluso con libros de 10 000 páginas o planos A0 a alta resolución.

> **Precisión importante:** los presupuestos documentados abajo limitan el **buffer de píxeles gestionado por CrabPDF** (salida de franjas y caché LRU de vistas previas), **no** el RSS total del proceso del sistema operativo (que incluye la biblioteca PDFium, fuentes del documento, OpenGL/egui y las asignaciones internas del controlador de impresión).

## 1. Presupuestos configurados (`crates/runtime/src/printing/budget.rs`)

| Componente | Windows x86 (32 bits) | Windows x64 / Linux x64 / macOS | Constante |
| --- | --- | --- | --- |
| Buffer de renderizado por franja/bloque | **6 MiB** (dentro del rango objetivo 4–8 MiB) | **16 MiB** | `DEFAULT_RENDER_BUFFER_X86` / `DEFAULT_RENDER_BUFFER_X64` |
| Piso mínimo en recuperación OOM | **256 KiB** | **256 KiB** | `MIN_RENDER_BUFFER_BYTES` |
| Caché LRU de vista previa reactiva | **32 MiB** | **32 MiB** | `DEFAULT_PREVIEW_CACHE_BYTES` |
| Límite de lado por superficie | `16 384 px` | `16 384 px` | `DEFAULT_MAX_SURFACE_SIDE_PX` |
| Límite de píxeles por cara | `256 000 000 px` | `256 000 000 px` | `DEFAULT_MAX_SURFACE_PIXELS` |

## 2. Comparativa de buffer sin acotar vs renderizado por franjas

| Papel y resolución | Dimensiones en píxeles | Framebuffer completo (RGBA8) | Pico de buffer x64 (16 MiB) | Pico de buffer x86 (6 MiB) | Modo automático |
| --- | --- | --- | --- | --- | --- |
| A4 @ 150 DPI | 1 240 × 1 754 px | 8.30 MiB | 8.30 MiB (1 franja) | 5.99 MiB (2 franjas) | Franjas 1D |
| A4 @ 300 DPI | 2 480 × 3 508 px | 33.19 MiB | 15.99 MiB (3 franjas) | 5.99 MiB (6 franjas) | Franjas 1D |
| A4 @ 600 DPI | 4 961 × 7 016 px | 132.78 MiB | 15.99 MiB (9 franjas) | 5.98 MiB (23 franjas) | Franjas 1D |
| A3 @ 600 DPI | 7 016 × 9 921 px | 265.53 MiB | 15.99 MiB (17 franjas) | 5.97 MiB (45 franjas) | Franjas 1D |
| A0 @ 300 DPI | 9 933 × 14 043 px | 532.11 MiB | 15.98 MiB (34 franjas) | 5.99 MiB (89 franjas) | Franjas 1D (2D si OOM ≤ 256 KiB) |

## 3. Política de asignación, reutilización y recuperación ante OOM

1. **Validación previa a cualquier reserva:** `MemoryBudget::validate_surface` y `checked_rgba_bytes` validan desbordamientos aritméticos (`checked_mul`), dimensiones nulas y superficies patológicas **antes** de solicitar memoria al asignador.
2. **Reserva falible y reutilización:** `ReusableBandBuffer::prepare` usa `Vec::try_reserve_exact`. Si una franja final es más pequeña que las anteriores, se reutiliza la capacidad existente sin realocar. Al terminar la cara, `buffer.release()` ejecuta `clear()` + `shrink_to_fit()` para devolver la memoria inmediatamente.
3. **Reducción de región antes que de DPI:** si `try_reserve_exact` falla con OOM recuperable, `MemoryBudget::shrink_for_oom()` divide a la mitad el tamaño del buffer de franja (16 MiB → 8 MiB → 4 MiB → 2 MiB → 1 MiB → 512 KiB → 256 KiB) y recalcula la partición (pasando automáticamente de franjas 1D a bloques 2D cuando 16 filas completas superan el presupuesto) **conservando intacta la resolución DPI solicitada**.
4. **Backpressure natural sin colas ilimitadas:** `render_face_banded` invoca síncronamente el callback `on_band(region, band_rgba)` y no renderiza la siguiente región hasta que el consumidor haya escrito o enviado la región actual.
5. **Streaming a disco para rasterizado de alta resolución:** en `render_plan_to_raster_files`:
   - Si la cara completa cabe en `budget.render_buffer_bytes`, se escribe un `.png` compacto de forma atómica.
   - Si la cara supera `budget.render_buffer_bytes` (p. ej. A4 @ 300/600 DPI o A0), cada franja 1D o bloque 2D se transmite directamente a un archivo `.bmp` top-down de 32 bits mediante `Seek` a su desplazamiento exacto `54 + (y * width + x) * 4`, garantizando que el heap nunca retenga el framebuffer completo.
6. **Entrega todo-o-nada:** `BandDeliveryTracker` verifica el orden secuencial y la cuenta exacta de regiones; una página solo se declara completada si el 100 % de sus franjas/bloques fueron renderizados y entregados sin error ni cancelación.

## 4. Caché de vista previa (`PreviewCache`) y control de concurrencia

- **Presupuesto LRU:** `32 MiB` por defecto (`DEFAULT_PREVIEW_CACHE_BYTES`). Las entradas menos usadas recientemente se expulsan antes de superar el límite.
- **Generaciones monotónicas (`PreviewGeneration`):** cualquier cambio de impresora, escala, orientación, márgenes o composición incrementa la generación y activa un debounce de 90 ms. Las respuestas de generaciones antiguas se descartan tanto en la cola del worker como en la UI; nunca sobrescriben una configuración más reciente.
- **Prefetch acotado:** `prioritized_preview_faces` solicita como máximo la cara visible y hasta 2 vecinas inmediatas (`[actual, actual + 1, actual - 1]`), con un máximo de 2 renderizados en vuelo simultáneos. Nunca se rasteriza un libro entero al abrir el diálogo.
- **Invalidación por revisión:** `preview_cache.invalidate_document(doc_id)` limpia inmediatamente la caché cuando cambia la revisión del contenido o la pestaña activa.
- **Limpieza de archivos temporales:** cada trabajo usa `WorkDirGuard` (limpieza en `Drop`), `PrintSnapshot::TemporaryCopy` elimina su copia temporal al destruirse, y `cleanup_stale_print_dirs` limpia directorios huérfanos de sesiones anteriores con más de 1 hora de antigüedad al abrir el diálogo o invocar la CLI.
