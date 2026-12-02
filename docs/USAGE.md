# Guía de uso

[Descargas de CrabPDF](https://mhalberto.github.io/crabpdf/) · [Índice del proyecto](../README.md)

## Abrir y leer

Abre archivos con el botón de carpeta, Ctrl+O o arrastrándolos a la ventana. Para mover un documento con su página, zoom y punto de lectura, arrastra la pestaña fuera de la barra. La pestaña original se cierra cuando la nueva ventana confirma la apertura. Pulsa Escape para cancelar el arrastre.

Si el archivo cambió en disco, pulsa el botón **Recargar** o **Ctrl+R** (**⌘+R** en macOS). CrabPDF vuelve a leer el archivo y conserva la vista cuando la paginación sigue siendo compatible.

Los documentos nuevos empiezan en lectura continua ajustada al ancho. **Vertical** aplica ese modo a un documento que ya estaba abierto. Los modos guardados de otros documentos se conservan.

Pulsa **Dos páginas** en la barra para mostrar las páginas lado a lado. Pulsa de nuevo para volver a una sola. En pantalla completa, lleva el puntero al borde superior para mostrar el mismo botón. **Ctrl+7** activa dos páginas y **Ctrl+6** vuelve a una página. Si quieres ver ambas completas, elige **Zoom → Ajustar a página**.

**Inicio** vuelve a la biblioteca sin cerrar las pestañas. El contexto de una portada permite quitarla del historial; no borra el archivo original. Los favoritos del panel corresponden al documento activo.

![Favoritos del documento abierto](screenshots/favorites.png)

## Integración con el sistema

En **Preferencias → Integración con el sistema** puedes consultar el registro de esta instalación y el lector PDF elegido por el sistema. Desde 0.8.5 el estado se consulta al volver de Configuración. **Consultar estado** permite refrescarlo en cualquier momento.

- **Windows.** Marca la opción de integración en el instalador para que Explorer ofrezca CrabPDF en **Abrir con**. En preferencias pulsa **Elegir CrabPDF como lector PDF…**. Confirma el registro si hace falta y, en **Aplicaciones predeterminadas**, selecciona CrabPDF para **.pdf**. Los instaladores x86 y x64 se identifican por separado. Si el instalador dejó un registro pendiente, usa **Reparar registro**.
- **Ubuntu DEB.** El gestor de paquetes instala y retira la entrada de escritorio. En el gestor de archivos abre las propiedades de un PDF y luego **Abrir con**, o usa la configuración de asociaciones de tu escritorio. El DEB anuncia PDF, EPUB, DjVu y CBZ. Para CBR, instala un decodificador RAR compatible con 7-Zip y abre el cómic desde el lector.
- **Linux TAR.** Extrae el paquete completo y abre CrabPDF directamente para usarlo en modo portable. Para añadirlo al menú y a **Abrir con** en tu cuenta, usa preferencias o ejecuta `./crabpdf --register-integration` desde el directorio extraído. Para retirar la entrada usa `./crabpdf --remove-integration`. Si mueves el paquete, retira la integración desde la ubicación anterior antes de registrarlo de nuevo. Tus preferencias y anotaciones se guardan en el perfil.

Desde la terminal, `crabpdf -- "-borrador.pdf" "Álgebra 1.pdf"` abre dos documentos en pestañas. El separador `--` permite pasar nombres que empiezan con un guion. Desde 0.8.5, los documentos abiertos desde el explorador o la terminal llegan a la ventana que ya usa el mismo perfil y ejecutable. Usa **Archivo → Nueva ventana** o la opción `--new-window` para abrir una ventana independiente. Las opciones de vista y presentación de la terminal se aplican en su propia ventana.

## Extensiones

Abre **Extensiones → Gestor de extensiones → Catálogo** e introduce el código de seis cifras. Pulsa **Consultar**, revisa la ficha y elige **Descargar e instalar**. CrabPDF abre la ficha del paquete en **Instaladas**. Pulsa **Activar** y después **Abrir herramienta**. La extensión también aparece en el menú **Extensiones**, donde puedes volver a abrir su panel.

Usa **100002** para OCR de ecuaciones, **100003** para Pomodoro o **100001** para el ejemplo de selección. Para OCR, abre su panel, descarga el modelo, selecciona el área de una ecuación y ejecuta **Reconocer como LaTeX**. Consulta el tamaño o retira el modelo desde **Preferencias → Almacenamiento**, incluso después de desinstalar el paquete. [Guía de extensiones](EXTENSIONS.md).

## Cuaderno y colecciones en 0.8

En un PDF, abre **Paneles → Cuaderno de lectura** o usa **Ctrl/⌘ + Mayús + J**. Guarda una cita con **Texto → Guardar en el cuaderno** o añade **Nueva nota**. Usa **Guardar nota** o **Ctrl/⌘ + Intro**. La página de cada entrada abre el pasaje y **Exportar Markdown…** guarda el cuaderno. El menú de cada entrada también exporta solo esa nota.

Las notas de un PDF idéntico se encuentran al abrirlo con otro nombre o ruta. Abre el cuaderno antes de mover un PDF con marcas antiguas para registrar su huella. Después, **Recuperar marcas** aplica las marcas registradas al PDF idéntico y conserva el archivo anterior. Los PDF modificados conservan cuadernos separados.

Desde **Paneles → Colecciones de lectura** guarda un grupo de pestañas. Cuando abres la colección, CrabPDF activa su pestaña de lectura y carga las demás al seleccionarlas.

## Impresión en 0.8

Abre **Archivo → Imprimir…** o pulsa **Ctrl/⌘ + P**. Elige la impresora y el rango, por ejemplo **2,4-7**. Puedes usar el área imprimible del controlador. En Linux y macOS se utiliza CUPS. La copia temporal contiene las páginas seleccionadas y requiere permiso de impresión de alta calidad.

## Actualizar CrabPDF

Abre **Ayuda → Buscar actualizaciones…**. CrabPDF consulta las publicaciones del proyecto cuando eliges esta acción. Si aparece **Descargar e instalar**, la app verifica el tamaño y SHA-256 del paquete antes de abrir el instalador. El diálogo distingue la última versión compatible, una publicación sin paquete para tu copia de CrabPDF y un paquete cuyos datos o descarga no se pudieron verificar.

- En Windows, la app guarda la sesión y se cierra para que el instalador actualice la carpeta registrada. Cierra también otras ventanas de CrabPDF si el instalador lo solicita.
- En Ubuntu, el paquete DEB se instala con apt. Autoriza la operación en el diálogo del sistema y vuelve a abrir CrabPDF al finalizar.
- En macOS, abre el enlace de descarga del DMG correspondiente a tu equipo e instala la aplicación desde ese paquete.
- En las ediciones portables, usa el enlace de descarga y extrae el paquete completo en una carpeta nueva. En Linux, la consulta usa curl.

Las preferencias, los favoritos y las anotaciones se conservan en el perfil de usuario.

## Seleccionar y marcar

En lectura continua, arrastra desde el primer carácter hasta la página que quieras. Mantén el botón presionado cerca del borde superior o inferior para seguir desplazándote. Pulsa **Ctrl+C** para copiar el texto en orden de documento y **Ctrl+V** para pegarlo en otra aplicación.

Para marcar texto de una página:

1. Haz doble clic sobre una palabra o arrastra para seleccionar el fragmento.
2. Abre **Marcas** y elige resaltar, subrayar y color.
3. Usa Ctrl+Z para deshacer la última marca.
4. Usa **Guardar una copia** para exportar un PDF con las anotaciones.

Las marcas se conservan localmente y no modifican el archivo original al aplicarlas. Los permisos del PDF pueden limitar la copia de texto. Si una conversión antigua carece de una firma de paginación compatible, se conservan las marcas y se muestra un aviso para evitar aplicarlas a otro texto.

En Windows también puedes copiar con **Ctrl+Insert**. Los campos de búsqueda mantienen sus propios atajos; la selección del documento no reemplaza el texto que copies desde un campo.

[Formatos y anotaciones](FORMATS_AND_ANNOTATIONS.md).

## Atajos

| Acción | Windows / Linux |
| --- | --- |
| Abrir / cerrar documento / guardar copia | Ctrl+O / Ctrl+W / Ctrl+S |
| Biblioteca | Ctrl+Mayús+H |
| Buscar / siguiente / anterior | Ctrl+F / F3 / Mayús+F3 |
| Desplazamiento vertical | Arriba/Abajo o K/J |
| Página anterior/siguiente; desplazamiento con zoom ampliado | Izquierda/Derecha o H/L |
| Página anterior / siguiente | P / N |
| Desplazar una pantalla | Re Pág / Av Pág / Espacio |
| Primera / última página | Inicio / Fin |
| Ir a página / paleta de comandos | Ctrl+G / Ctrl+K |
| Zoom / ajustar página / tamaño real / ancho | Ctrl y +/− / Ctrl+0 / Ctrl+1 / Ctrl+2 |
| Una página / enfrentadas / libro | Ctrl+6 / Ctrl+7 / Ctrl+8 |
| Siguiente pestaña / reabrir cerrada | Ctrl+Tab / Ctrl+Mayús+T |
| Recargar el archivo desde disco | Ctrl+R / ⌘+R |
| Pantalla completa / presentación | F11 / F5 |
| Invertir / restaurar colores | F6, también Mayús+I |
| Barra / menú / panel lateral | F8 / F9 / F12 |
| Copiar selección / seleccionar toda la página | Ctrl+C / Ctrl+A |
| Resaltar / subrayar selección | Ctrl+Mayús+L / Ctrl+Mayús+U |
| Deshacer última marca | Ctrl+Z |

En macOS se usa ⌘ para acciones de aplicación. ⌘+G busca el siguiente resultado, ⌘+Alt+G va a una página y ⌘+0 muestra tamaño real. La matriz gráfica macOS todavía necesita validación.

F11 oculta las barras. Acerca el puntero al borde superior para mostrar los controles flotantes; F12 abre temporalmente el panel lateral. Escape o F11 salen de pantalla completa. Las flechas conservan su función de edición cuando hay un campo de texto, menú o diálogo activo.

La inversión con F6 afecta a la lectura y no cambia el PDF guardado. **Reducir movimiento**, en Preferencias, desactiva las transiciones de la interfaz.

## Línea de comandos

```sh
crabpdf --page 2 --zoom fit-page --view facing documento.pdf otro.pdf
crabpdf --search reader --rotate 90 --continuous documento.pdf
crabpdf --colors inverted documento.pdf
crabpdf --config perfil.toml documento.pdf
crabpdf --help
```

También se aceptan `-page`, `-zoom`, `-view`, `-search`, `-fullscreen` y `-presentation`. Los parámetros todavía no implementados producen un error explícito. En Windows release, la ayuda y los errores CLI aparecen en un diálogo porque el ejecutable no abre una consola.

Los parámetros de vista explícitos prevalecen sobre la posición guardada. La lista completa está en `--help` y en [src/cli.rs](../src/cli.rs).

## Preferencias y datos

| Sistema | Archivo de preferencias predeterminado |
| --- | --- |
| Windows | `%APPDATA%/rust-reader/preferences.toml` |
| macOS | `~/Library/Application Support/rust-reader/preferences.toml` |
| Linux | `$XDG_CONFIG_HOME/rust-reader/preferences.toml` o `~/.config/rust-reader/preferences.toml` |

El nombre heredado `rust-reader` y las variables `RUST_READER_*` se conservan por compatibilidad. No cambies esas rutas para adoptar el nombre nuevo sin migrar primero los datos.

- `--config` o `RUST_READER_CONFIG` eligen otro archivo de preferencias.
- `CRABPDF_DATA_DIR` permite separar la raíz de datos derivados.
- `RUST_READER_PDFIUM` indica una biblioteca PDFium concreta.
- `CRABPDF_FORMAT_TOOLS` indica dónde están los conversores.

Las preferencias contienen rutas del historial, favoritos y sesiones. La restauración de sesión se habilita en Preferencias. Las contraseñas no se persisten.

Las portadas se guardan en `covers/`, junto al perfil. Su clave incorpora ruta, tamaño y fecha del archivo; la caché conserva hasta 64 PNG y las texturas tienen un límite de 8 MiB. El guardado de posición agrupa cambios durante 500 ms. Un cambio del archivo o su paginación puede invalidar la posición guardada.

Las escrituras de preferencias ocurren fuera de la UI, combinan cambios de varias ventanas bajo bloqueo y usan reemplazo atómico. Esto no equivale a un historial completo de navegación persistente ni a tener resueltos todos los conflictos de sesiones concurrentes.

## Compatibilidad comprobada

| Entorno | Evidencia disponible | Pendiente |
| --- | --- | --- |
| Windows 10 x64 | Interfaz, motor, instalación y lectura local | Más equipos, GPU y escalas |
| Windows x86 | Proceso bajo WOW64 y CI | SO Windows de 32 bits nativo |
| Windows 11 | Objetivo de compatibilidad | Prueba física específica |
| Ubuntu 24.04 x64 | DEB instalado, hashes y ventana del lector bajo Xvfb/Mesa | Escritorio físico y Wayland |
| Otras distribuciones Linux | TAR para glibc 2.36 o posterior | Validación propia por distribución |
| macOS Intel / ARM | CI de compilación y pruebas PDF | Interfaz física, otros formatos e instalador |

[Historial y versiones publicadas](https://mhalberto.github.io/crabpdf/historial/). Las funciones pendientes de 1.0 están en [ROADMAP.md](ROADMAP.md).
