# Validación y límites

Este documento orienta sobre la evidencia vigente. Los comandos reproducibles están en [Desarrollo](DEVELOPMENT.md); los resultados históricos se conservan por separado.

## Entrega 0.9.4

La [CI](https://github.com/MHAlberto/crabpdf/actions/runs/53170799483) aprobó 6/6 en verde: Windows x64 y x86 (instalación, actualización desde 0.8.2, desinstalación y prueba de coexistencia x64/x86), Ubuntu 24.04 x64, macOS Apple Silicon y macOS Intel. Los paquetes de [Linux y macOS Apple Silicon](https://github.com/MHAlberto/crabpdf/actions/runs/53170811201) comprobaron la apertura gráfica de PDF, EPUB, DjVu y CBZ.

En Windows 10 x64 (`NT 10.0.19045.0`, Rust `1.96.0`, PDFium `7881`) se validaron además localmente:
- `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` y 176 pruebas del workspace (`tests/architecture.rs`, `tests/print_engine.rs` y suites por crate).
- Pruebas nativas con PDFium 7881: 15/15 en `tests/native_pdf.rs` y 3/3 en `tests/print_engine.rs` (equivalencia visual página completa vs franjas 1D y bloques 2D con 0 píxeles de error en transparencias/imágenes/bloques 2D y delta máximo 2/255 en diagonales AA, composición vectorial de folletos/N-up/recorte/anotaciones, streaming BMP bajo presupuesto x86 de 6 MiB, documento real de 10 000 páginas, PDF protegido y consulta de solo lectura de impresoras reales).
- Benchmarks reproducibles `--release` (`examples/print_benchmark.rs`) y capturas reales del diálogo de impresión en tema claro y oscuro (`examples/print_dialog_smoke.rs`).

**Límites declarados:** los instaladores Windows se publican sin firma digital; los paquetes macOS usan firma ad hoc sin notarización; quedan pendientes la prueba física en papel y la validación de los adaptadores CUPS contra una cola de impresión física activa en Linux y macOS. [Notas de 0.9.4](releases/v0.9.4.md) · [Procedencia](releases/v0.9.4-publication.json) · [Soporte por plataforma](printing/PLATFORM_SUPPORT.md) · [Benchmarks](printing/BENCHMARKS.md).

## Entrega 0.9.3

La [CI](https://github.com/MHAlberto/crabpdf/actions/runs/53159234498) aprobó Windows x64/x86 (incluyendo instalación, actualización desde 0.8.2 y desinstalación), Ubuntu x64 y macOS Apple Silicon (más compilación y pruebas en macOS Intel). Los paquetes de [Linux y macOS Apple Silicon](https://github.com/MHAlberto/crabpdf/actions/runs/53159235989) comprobaron la apertura gráfica de PDF, EPUB, DjVu y CBZ. Se añadió recorte nativo de imágenes del PDF y rediseño de los menús y paneles de las 8 extensiones oficiales (`100001`–`100008`), compatibles con el catálogo `crabpdf-extension-packages-0.9`. [Notas de 0.9.3](releases/v0.9.3.md) · [Procedencia](releases/v0.9.3-publication.json).

## Entrega 0.9.2

La [CI](https://github.com/MHAlberto/crabpdf/actions/runs/53152543324) aprobó Windows x64/x86 (incluyendo instalación, actualización desde 0.8.2, coexistencia y desinstalación), Ubuntu x64 y macOS Intel/Apple Silicon. Los paquetes de [Linux y macOS Apple Silicon](https://github.com/MHAlberto/crabpdf/actions/runs/53152547901) comprobaron la apertura gráfica de PDF, EPUB, DjVu y CBZ. Las 8 extensiones oficiales (`100001`–`100008`) se actualizaron con compatibilidad `<0.10.0` en `crabpdf-extension-packages-0.9`. [Notas de 0.9.2](releases/v0.9.2.md) · [Procedencia](releases/v0.9.2-publication.json).

## Entrega 0.8.7

El 2 de diciembre de 2026 pasaron formato, Clippy y las 128 pruebas del workspace en Windows x64 con Rust 1.96.0. Con PDFium 7881 se comprobaron Organizar PDF, Editar y firmar PDF, anotaciones, recuperación de importaciones y Kindle, además de `document_chrome_smoke` para traslado de pestañas entre ventanas. Quedaron pendientes la verificación completa de la muestra DjVu y la impresión con impresora real. [Notas de 0.8.7](releases/v0.8.7.md) · [Procedencia](releases/v0.8.7-publication.json).

## Entregas 0.8.5 y 0.8.6

La 0.8.5 incorporó reutilización de instancia autenticada por perfil, reparación de registro en Windows y turnos acotados de búsqueda frente a precarga ([notas](releases/v0.8.5.md), [validación](releases/v0.8.5-validation.json)). La 0.8.6 añadió verificación SHA-256 en streaming de descargas, límite de 32 MiB en perfil y omisión de reescrituras sin cambios ([notas](releases/v0.8.6.md), [validación](releases/v0.8.6-validation.json), [procedencia](releases/v0.8.6-publication.json)).

## Entrega 0.8.2

Windows x64 y x86 pasaron instalación, actualización desde 0.8.1, desinstalación y coexistencia. Ubuntu 24.04 verificó la instalación y purga del DEB y el registro por usuario del TAR. Linux y macOS abrieron PDF, EPUB, DjVu y CBZ en los entornos indicados.

El [registro de publicación](releases/v0.8.2-publication.json) conserva los hashes de los archivos públicos y su procedencia. El [informe de validación](releases/v0.8.2-validation.json) documenta las pruebas de aceptación y sus límites.

## Entrega 0.8.1

La [CI](https://github.com/MHAlberto/crabpdf/actions/runs/44921345851) aprobó Windows x64 y x86, Ubuntu x64 y macOS Intel y Apple Silicon. En Windows verificó instalación, actualización desde 0.8.0 y desinstalación. La [matriz de empaquetado](https://github.com/MHAlberto/crabpdf/actions/runs/44921408638) abrió PDF, EPUB, DjVu y CBZ en los paquetes de Linux y macOS.

En el recorrido gráfico de Windows x64, un recorte se ejecutó con Enter desde el panel lateral. Se verificaron el reloj, las estadísticas guardadas tras cerrar y la franja sobre el PDF. El [registro de publicación](releases/v0.8.1-publication.json) conserva los hashes de los 16 archivos públicos.

## Entrega 0.8.0

En Windows x64 pasaron las pruebas del workspace, Clippy con AccessKit habilitado y las 15 pruebas del motor PDFium. El recorrido gráfico guardó una cita con su región mediante el atajo del cuaderno y comprobó que la nota seguía asociada al PDF después de renombrarlo. El catálogo público instaló el paquete 100001 en un perfil de prueba y lo dejó desactivado. La prueba de preparación para impresión conservó las anotaciones, verificó el rango y confirmó que el PDF original conservó sus bytes.

GitHub Actions aprobó las cinco plataformas de la [CI](https://github.com/MHAlberto/crabpdf/actions/runs/44840990889). Los paquetes de [Linux y macOS](https://github.com/MHAlberto/crabpdf/actions/runs/44841034103) se probaron con PDF, EPUB, DjVu y CBZ. En Windows se verificó la instalación, actualización desde 0.7.0 y desinstalación en x64 y x86. El [registro de publicación](releases/v0.8.0-publication.json) incluye los SHA-256.

El recorrido de impresión termina antes de entregar el trabajo a una impresora. Tampoco acredita la navegación con un lector de pantalla. AccessKit se activa con el feature `accessibility`.

## Entrega 0.7.0

El [registro de publicación](releases/v0.7.0-publication.json) enlaza la compilación y las pruebas de Windows x64/x86, Linux x64 y macOS Intel y Apple Silicon. En Windows se probó la actualización real desde 0.6.0. Las pruebas visuales de Linux y macOS verificaron PDF, EPUB, DjVu y CBZ. Los instaladores Windows se publicaron sin firma y macOS usó firma ad hoc sin notarización.

## Entrega 0.4.4

La [CI de la etiqueta](https://github.com/MHAlberto/crabpdf/actions/runs/43248754570) pasó en Windows x64/x86, Ubuntu x64 y macOS Intel/ARM. Los instaladores Windows se comprobaron con instalación, actualización, desinstalación y validación de los archivos instalados. En recorridos release locales Windows x64/x86 se seleccionó y copió texto hasta la página seis.

El [workflow Linux](https://github.com/MHAlberto/crabpdf/actions/runs/43248755067) compiló los paquetes sobre Debian 12 y glibc 2.36, instaló el DEB en Ubuntu 24.04 limpio y abrió PDF, EPUB, DjVu y CBZ mediante Xvfb/Mesa. El [registro de publicación](releases/v0.4.4-publication.json) y la [validación](releases/v0.4.4-validation.json) conservan la procedencia, los hashes y los límites de estas pruebas.

## Entrega 0.4.3

La [CI de la etiqueta](https://github.com/MHAlberto/crabpdf/actions/runs/41312566793) pasó en Windows x64/x86, Ubuntu x64 y macOS Intel/ARM, incluyendo las regresiones nativas de marcas. Los instaladores Windows se comprobaron mediante instalación, actualización, desinstalación y verificación de los archivos instalados.

La [validación local](releases/v0.4.3-validation.json) recoge 116 pruebas por arquitectura Windows, fuentes/tamaños/giro/recorte en 36 combinaciones de subrayado y comprobaciones del resaltado y el evento Copiar. Los recorridos gráficos locales usan perfiles aislados; las capturas no son una medición global de velocidad.

El [registro de publicación](releases/v0.4.3-publication.json) identifica los paquetes procedentes de CI, sus hashes y límites. Linux se compiló en Debian 12/glibc 2.36 y el DEB se instaló en Ubuntu 24.04 limpio, con capturas PDF, EPUB, DjVu y CBZ mediante Xvfb/Mesa. La validación macOS de esta entrega cubre compilación y motor nativo; no acredita una revisión gráfica física ni publica instaladores para macOS.

## Entrega 0.4.2

El [registro local de 0.4.2](releases/v0.4.2-validation.json) conserva la revisión de fuentes, hashes, compilaciones release x64/x86, clippy, regresiones y comparación de memoria. Pasaron 112 pruebas por arquitectura con los casos nativos habilitados en debug; el ajuste final de alineación tiene además regresiones propias y una [captura nativa x64](screenshots/properties-0.4.2.png). Los ZIP y las fuentes de conversores se verificaron con `Verify-Portable.ps1`.

El [registro de publicación](releases/v0.4.2-publication.json) identifica etiqueta, commit, hashes públicos y la [CI aprobada](https://github.com/MHAlberto/crabpdf/actions/runs/40737537305) en Windows x64/x86, Ubuntu x64 y macOS Intel/ARM. La CI también comprobó instalación, actualización y desinstalación en Windows; se publican los portables locales medidos y los [instaladores de CI con su evidencia](releases/v0.4.2-installers-validation.json).

El [paquete Ubuntu 0.4.2](releases/v0.4.2-linux-validation.json) se compiló con Rust 1.96.0 sobre Debian 12 y glibc 2.36. El [job Linux aprobado](https://github.com/MHAlberto/crabpdf/actions/runs/40745581751/job/123018362519) comprobó hashes y dependencias del DEB instalado en Ubuntu 24.04 limpio y capturó PDF, EPUB, DjVu y CBZ con Xvfb/Mesa. [Captura PDF](screenshots/0.4.2-linux-x64.png). El registro distingue el commit de empaquetado de la etiqueta de las fuentes de la aplicación.

El recorrido sintético mostró un pico residente mediano de 261.5 a 169.2 MiB, sin acreditar una aceleración global. Véanse el método y los límites en [Rendimiento](PERFORMANCE.md). No se ha probado un SO Windows de 32 bits nativo.

## Entrega 0.4.1

| Evidencia | Qué acredita | Qué no acredita |
| --- | --- | --- |
| [CI de la revisión etiquetada](https://github.com/MHAlberto/crabpdf/actions/runs/40565789343) | Compilación y pruebas en Windows x64/x86, Ubuntu x64 y macOS Intel/ARM | Matriz gráfica física completa |
| [Registro de publicación](releases/v0.4.1-publication.json) | Procedencia de paquetes CI Windows, hashes, instalación/upgrade/uninstall y comprobación Ubuntu | Certificación de seguridad o firma digital |
| [Validación local](releases/v0.4.1-validation.json) | 105 pruebas locales, geometría de ventana, interacción y cinco mediciones de la compilación local | Que el binario local tenga el mismo hash que uno compilado en GitHub |
| [Rendimiento](PERFORMANCE.md) | Método, muestras, cambios conservados y experimento de caché descartado | Una mejora global porcentual frente a 0.4.0 |

Windows x86 se comprueba bajo WOW64. Ubuntu usa Docker, Mesa y Xvfb; la ventana instalada y F6 se comprobaron mediante captura directa. La captura del escritorio completo devolvía negro en ese entorno, por lo que no se utiliza como evidencia de representación correcta.

Windows 11 físico, Windows de 32 bits nativo, Wayland, otras distribuciones, macOS gráfico y tecnologías de asistencia siguen necesitando pruebas propias. La ausencia de un fallo en CI no cierra esas rutas.

## Tipos de comprobación

- **Bibliotecas y contratos:** reglas, geometría, protocolo, perfil y dirección de dependencias.
- **Motor nativo:** PDFium y conversores con documentos originales de tests/fixtures.
- **Interacción:** RawInput en una aplicación nativa para navegación, marcas, búsqueda y pestañas.
- **Ventana:** observación del cliente y monitor, además del framebuffer.
- **Distribución:** hashes, bibliotecas, licencias, instalación, actualización y desinstalación.
- **Documentación y web:** destinos locales versionados, generación de recursos, accesibilidad estructural y revisión en navegador.

Las pruebas marcadas como ignoradas requieren una ejecución explícita con sus dependencias. Las capturas añaden coste y no sirven por sí solas para medir latencia de presentación.

## Registrar una revisión

Guarda el commit, estado de fuentes, versión de herramientas, plataforma y comandos. Para paquetes, registra hashes y procedencia. Para medidas, conserva muestras, corpus y límites. Separa evidencia previa y posterior; no sumes ejecuciones solapadas como si fueran casos independientes.

Los logs, perfiles aislados y capturas de trabajo van en artifacts, fuera de Git. Los registros resumidos que sustentan una entrega permanecen en releases o en los directorios de evidencia correspondientes.

[Informes antiguos](history/README.md) · [Migración](architecture/PHASE_6.md) · [Pendientes 1.0](V1_PLAN.md)
