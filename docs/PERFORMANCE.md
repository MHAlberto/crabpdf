# Rendimiento y memoria

## CrabPDF 0.8.5 en Windows x64

Se alternaron cinco ejecuciones por versión con el mismo [instrumento](../examples/workload_probe.rs), la misma biblioteca PDFium y diez PDF sintéticos que sumaban 141.651.470 bytes. La sonda solicita las mismas páginas en el mismo orden y mide el proceso del motor.

| Mediana por versión | 0.8.2 | 0.8.5 |
| --- | ---: | ---: |
| Pico de RAM residente | 54,55 MiB | 53,17 MiB |
| Pico de memoria privada | 48,54 MiB | 48,54 MiB |
| Primera página del primer documento | 31,02 ms | 29,33 ms |
| Latencia p95 de raster al navegar | 22,09 ms | 21,86 ms |
| CPU acumulada | 1,50 s | 1,48 s |

La variación entre ejecuciones solapa la diferencia observada. Este recorrido mide el raster del motor y excluye la presentación en GPU, la interfaz y el canal de apertura de archivos. El ensayo del planificador comprueba que se ejecuta una página de búsqueda tras cuatro renders anticipados y que las páginas visibles conservan prioridad. Los recorridos gráficos comprobaron búsqueda y restauración de pestañas. [Datos de 0.8.5](releases/v0.8.5-validation.json).

## CrabPDF 0.8.0 en Windows x64

Se compiló el mismo [instrumento de medición](../examples/workload_probe.rs) sobre 0.7.0 y 0.8.0 con PDFium 7881. El corpus de prueba tenía diez PDF sintéticos de 48 páginas y sumaba 141.651.470 bytes. Cada ejecución abrió todos los documentos y solicitó dos veces el raster de la primera página, la central y la última. Se alternó el orden de las versiones en cinco ejecuciones por versión.

| Mediana por versión | 0.7.0 | 0.8.0 |
| --- | ---: | ---: |
| Pico de memoria residente | 53,31 MiB | 52,27 MiB |
| Primera página preparada | 27,87 ms | 23,75 ms |
| Latencia p95 al navegar | 25,90 ms | 38,72 ms |
| CPU acumulada | 1,45 s | 1,50 s |
| ZIP Windows x64 local | 44,74 MB | 45,00 MB |

La prueba cubre el proceso de medición y el motor PDFium, excluye la GPU y la presentación de la interfaz. La latencia p95 varió entre 23,23 y 134,96 ms en 0.7.0, y entre 24,21 y 80,27 ms en 0.8.0. El resultado de navegación registró latencias mayores en la mediana. Se necesitarían mediciones más controladas para atribuir la diferencia a un cambio del lector.

## CrabPDF 0.6 en Windows x64

Se compararon 0.5.5 y 0.6.0 en el mismo equipo Windows 10 con la misma biblioteca PDFium. La sesión de prueba tenía diez PDF locales que sumaban 954.412.014 bytes. Ambas ejecuciones recibieron la misma lista y el mismo PDF activo. El perfil y los datos de prueba quedaron aislados.

| Restauración de sesión | 0.5.5 | 0.6.0 |
| --- | ---: | ---: |
| Tiempo hasta el título del PDF activo | 16,07 s | 1,39 s |
| Pico de RAM residente durante 25 s | 1.482,0 MiB | 84,8 MiB |
| RAM residente a los 25 s | 1.476,3 MiB | 83,6 MiB |
| CPU acumulada durante 25 s | 7,33 s | 0,91 s |

El lector abre el PDF activo y mantiene en el perfil el resto de las pestañas. Cada PDF pendiente se abre al seleccionar su pestaña. Se midió un recorrido por versión. El título indica que la apertura llegó a la interfaz. El recorrido gráfico de restauración comprobó por separado el render, la posición de lectura, la escala y la prioridad de los argumentos de inicio. Las cifras pueden variar según el PDF activo, el equipo y la caché del sistema.

La segunda prueba abrió los diez PDF y renderizó la primera página, la central y la última, dos veces cada una, al 125 %. Se midieron tiempo de CPU y conjunto de trabajo del proceso de manera externa. `workload_probe` genera un registro de páginas, bytes y tiempos por fase sin incluir nombres de documentos.

```powershell
cargo run --locked --release --example workload_probe -- artifacts/workload-probe PDF1 PDF2
```

Con los diez PDF abiertos, el pico de RAM residente pasó de 2.215 a 2.217 MiB y la CPU acumulada pasó de 15,78 a 15,55 s. El conjunto de trabajo máximo quedó en el mismo rango en este recorrido.

Se descartó limitar el motor a tres documentos residentes. El pico bajó de 2.215 a 2.117 MiB, pero la CPU subió de 15,78 a 46,02 s. La lectura por búfer de 64 KiB también se descartó. Alcanzó 2.217 MiB y 18,41 s de CPU. El ahorro medido al restaurar la sesión aplica a los documentos que todavía no se han abierto.

## Visor de 0.4.5 en Windows

El visor y la captura de la posición de lectura consultan solo las filas cercanas a la vista. Al construir el diseño, cada página se mide una vez y las filas se preparan sin listas temporales por par. Las páginas sin mosaicos tampoco necesitan reservar una lista para dibujarse.

Comparación local de las fuentes de 0.4.4 y 0.4.5 en Windows x64, Intel Core i5-9400, Rust 1.96.0 con optimización y LTO delgado. Se usaron páginas sintéticas de tamaños mixtos, vista continua de 1080 × 780 y nueve muestras alternadas por operación. Cada muestra midió 10 009 consultas o 100 construcciones. Se comprobó la igualdad de la geometría y de las páginas encontradas frente al recorrido completo.

| Páginas y vista | Consulta 0.4.4 → 0.4.5 (µs) | Construcción 0.4.4 → 0.4.5 (µs) |
| --- | ---: | ---: |
| 1 000, una página | 0.617 → 0.073 | 184.726 → 18.935 |
| 1 000, dos páginas | 0.607 → 0.082 | 101.163 → 10.171 |
| 10 000, una página | 9.711 → 0.167 | 2873.549 → 213.128 |
| 10 000, dos páginas | 9.467 → 0.171 | 1412.489 → 138.968 |

Las cifras son medianas de las operaciones de diseño. La prueba excluye PDFium, la GPU y el tiempo de apertura del documento.

## Primera revisión de 0.4.1

Fecha: 27 de octubre de 2026. Base de código: `b043142` (atajo F6), posterior a la publicación pública 0.4.0. Esta revisión combina el arreglo de la barra solicitado con cambios pequeños y verificables; no cambia motores, dependencias, presupuestos de memoria ni formatos admitidos.

## Cambios conservados

| Zona | Trabajo eliminado o error corregido | Alcance |
| --- | --- | --- |
| Barra (`src/ui/chrome.rs`) | El scroll horizontal ocupa el ancho real de las pestañas, dejando el espacio libre para `StartDrag` | Mover la ventana no inicia una separación de pestaña. Los controles comparten el centro vertical |
| Ayuda de pestañas | La ruta completa se formatea dentro del callback de hover | Evita construir esa cadena por pestaña y frame cuando no se muestra la ayuda |
| Título nativo (`src/ui/mod.rs`) | Comparación de identidad del documento antes de preparar el texto | Evita asignar el nombre y título en cada llamada de lógica sin cambios. Actualiza al cambiar de libro o volver a Inicio |
| Portadas (`crates/runtime/src/covers.rs`) | El encoder PNG toma prestado el RGBA del render | Evita una copia temporal de `ancho × alto × 4` bytes por portada guardada; conserva el PNG y la escritura atómica |
| Instrumentación (`examples/performance_probe.rs`) | El cierre del intervalo de reposo se atiende también en lógica | En egui 0.36 un temporizador puede ejecutar lógica sin otro frame UI. La sonda ya no debe depender de pintar para terminar |

No se interpreta el ahorro de asignaciones como un porcentaje de mejora de FPS, apertura o RSS total.

## Experimento descartado

Se midió la caché real con `crates/runtime/examples/cache_bench.rs`: claves `RenderKey`, 8/32/128 entradas, 40 000 consultas por muestra, una ronda de calentamiento y nueve muestras. El candidato recorría las entradas mutables y actualizaba su edad directamente, evitando clonar la clave y repetir el hash.

Las primeras medianas mejoraron con ocho entradas, pero con 128 pasaron aproximadamente de 220 a 424 ns en `most_recent` y de 232 a 476 ns en `best_match`. Se descartó el candidato y `cache.rs` conserva el algoritmo de la base. Procesos distintos tienen semillas de HashMap distintas; esta prueba exploratoria no establece una distribución global ni un p95. Los resultados sólo justifican no adoptar un cambio con una señal de regresión en el caso denso.

Para repetir con el algoritmo productivo:

```powershell
cargo run -p crabpdf-runtime --release --example cache_bench -- artifacts/cache-current.json
```

El banco usa únicamente CPU, no abre documentos ni mide GPU, interfaz o importación.

## Revisión y siguientes mediciones

| Módulo | Situación observada | Siguiente trabajo, condicionado a medir |
| --- | --- | --- |
| Core / layout | La UI conserva el layout en un `Arc` y lo reconstruye cuando cambia su especificación | Medir documentos con miles de páginas y el coste de localizar páginas visibles antes de añadir índices |
| Application / selección y búsqueda | Las reglas no hacen I/O; seleccionar o extender un rango no copia el contenido de la página | Medir páginas con muchas líneas/glifos antes de cambiar la búsqueda de palabras o geometría |
| UI / movimiento | Render previo y geometría se reutilizan; movimiento continuo y marcas tienen recorridos de regresión nativos | Separar coste de hit testing, envío a GPU y presentación. Evitar sondeo permanente o animaciones adicionales para ocultar latencia |
| Runtime / render y caché | PDFium tiene un único propietario; se mantienen límites CPU/GPU/texto y canales acotados | Registrar aciertos, fallbacks y expulsiones con corpus real. El experimento anterior no se aplica |
| Importadores | La importación ya está separada del render; se preservan cancelación, límites y caché verificada | Comparar caché vacía/caliente por formato, incluyendo CPU/RSS del conversor hijo |
| Perfil y almacenamiento | `ProfileSession` prepara el guardado fuera de la UI; escritura atómica y reconciliación entre ventanas | Medir perfiles grandes y sesiones concurrentes antes de cambiar la política de guardado |
| Desktop | Diálogos y arranque quedan en adaptadores; el título ya usa identidad | Medir arranque por fases, resolución de herramientas y descubrimiento nativo en procesos nuevos |
| Distribución | Siguen los mismos motores, logo, licencias y características | Comparar ejecutable, DLL, conversores, ZIP e instalador por separado. No quitar formatos ni verificaciones para bajar tamaño |

## Referencia local Windows x64

Cinco procesos release en Intel Core i5-9400, escala 100 %, con PDF sintético de 24 páginas y EPUB de prueba. Disponibilidad observada por la sonda:

| Operación | Mediana | Mínimo–máximo |
| --- | ---: | ---: |
| Apertura PDF desde la app | 106.2 ms | 93.5–144.9 ms |
| Arranque de eframe hasta página disponible | 428.2 ms | 386.9–480.3 ms |
| Página siguiente precargada | 20.0 ms | 15.5–27.6 ms |
| Última página sin precargar | 46.5 ms | 31.4–75.1 ms |
| Desplazamiento, incluyendo estabilidad de 80 ms | 350.5 ms | 322.6–382.8 ms |
| Reabrir PDF en el mismo proceso | 81.4 ms | 69.0–190.9 ms |
| EPUB con caché de importación vacía | 316.5 ms | 152.4–464.4 ms |

El pico de working set del lector varió de 117.6 a 124.4 MiB (mediana 118.6 MiB). En cuatro intervalos de reposo no se contabilizó CPU y en el primero se midió 3.97 % de un núcleo; los intervalos duraron entre 3.88 y 3.98 segundos. La resolución del contador y la duración impiden interpretar esto como consumo permanentemente nulo.

El ejecutable x64 pasó de 11 400 192 a 11 366 400 bytes (−33 792 bytes, −0.30 %). El ZIP completo ocupa 43 597 347 bytes y el instalador 31 909 189 bytes; incluyen motores y licencias. Sus tamaños no equivalen al ejecutable aislado.

## Evidencia y límites

El registro versionado de esta entrega está en [releases/v0.4.1-validation.json](releases/v0.4.1-validation.json). Los logs, capturas y mediciones detalladas quedan en `artifacts/performance-chrome/`, ignorado por Git. La sonda se ejecuta sin compilación ni recorridos gráficos simultáneos, con datos de prueba propios.

La medición de apertura/navegación es disponibilidad después de enviar UI, no tiempo de presentación física. El observador sólo mide el proceso lector; no GPU ni recursos de conversores. Se registran min/mediana/max con un corpus sintético; la caché del sistema operativo no se controla. No hay una referencia de latencia equivalente anterior al arreglo de la sonda: una medición actual sirve de referencia para futuros cambios, no demuestra una aceleración respecto a 0.4.0. A00 y la aceptación cuantitativa completa de A07 siguen abiertas.

## Revisión de memoria de 0.4.2

28 de octubre de 2026, Windows x64. Se compararon tres procesos release de cada versión con tres copias del mismo PDF original de 24 páginas, zoom 125 %, viewport de 1080 × 780 puntos y dos recorridos completos: 144 visitas por proceso. El PDF procede del generador de `scripts/Measure-Architecture.ps1`. No se utilizaron documentos personales.

| Medida | 0.4.1 | 0.4.2 |
| --- | ---: | ---: |
| Mediana del pico residente muestreado | 261.5 MiB | 169.2 MiB |
| Rango de los picos residentes | 260.5–267.2 MiB | 169.1–171.0 MiB |
| Mediana del pico de memoria privada comprometida | 361.5 MiB | 266.8 MiB |
| Mediana de disponibilidad al navegar | 119.8 ms | 124.8 ms |
| Mediana del p95 de disponibilidad por proceso | 145.6 ms | 141.5 ms |
| Mediana de CPU total observada por proceso | 11.42 s | 11.78 s |

La reducción del pico residente mediano fue de **92.3 MiB, un 35.3 %**. El motor libera el RGBA recibido por la interfaz mediante `release_render`, evitando conservar la misma página en la caché CPU y como textura. La caché visual sigue teniendo su presupuesto anterior. Los documentos nativos, el texto, las portadas y los recursos del controlador siguen ocupando memoria.

Las medidas de disponibilidad incluyen una espera fija de estabilidad de 100 ms. La mediana aumentó aproximadamente 5 ms y el p95 disminuyó aproximadamente 4 ms; esta tanda no acredita una aceleración general. Tras expulsar una textura, volver a esa página puede necesitar otro render. El ahorro observado corresponde a este corpus, no establece un máximo de RAM y no descarta problemas específicos de otros documentos.

El muestreo usa un intervalo objetivo de 25 ms. No incluye GPU ni conversores; las cachés del sistema y las demás cargas del escritorio no están controladas. Las compilaciones y capturas propias terminaron antes de medir. Una tanda incompleta por bloqueo del marcador de la sonda se descartó; el observador final abre ese marcador permitiendo escrituras concurrentes.

Para repetir con un PDF de al menos 24 páginas:

```powershell
cargo build --locked --offline --release --target x86_64-pc-windows-msvc --example memory_probe
./scripts/Test-Memory.ps1 -Fixture ruta/al/corpus.pdf -ReportRoot artifacts/memory-new -Runs 3
```

Con menos páginas, el recorrido es más corto. El ejecutable de referencia de 0.4.1 se compiló con la misma secuencia de navegación antes de cambiar el motor. La sonda de 0.4.2 añade un modo opcional `--properties` para capturar la ventana nativa, desactivado durante las mediciones. No se comparan estos números con la sonda breve de 0.4.1 descrita arriba, que no llenaba las cachés con este recorrido.

El [registro de 0.4.2](releases/v0.4.2-validation.json) conserva hashes de ejecutables y corpus, valores por proceso, comandos y límites. Los informes completos quedan en `artifacts/release-0.4.2/memory-before-final/` y `memory-after-verified/`. La [captura de propiedades](screenshots/properties-0.4.2.png) y las pruebas de disposición cubren el cambio visual; la prueba nativa de liberación comprueba el último propietario del buffer y la igualdad de píxeles al renderizar de nuevo.
