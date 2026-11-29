# Instalador de Windows

La entrega pública actual es [0.8.6](https://github.com/MHAlberto/crabpdf/releases/tag/v0.8.6). [Índice](README.md) · [Desarrollo](DEVELOPMENT.md)

## Comportamiento

El instalador EXE usa NSIS Modern UI 2, el logo original y los iconos generados por build.rs. Está disponible en x64 y x86. Instala por usuario en `%LOCALAPPDATA%/Programs/CrabPDF-x64` o `CrabPDF-x86`, sin pedir privilegios de administrador.

Ofrece acceso en Inicio, acceso de escritorio opcional y registro de formatos para **Abrir con** y **Aplicaciones predeterminadas**. La opción de integración empieza marcada en una instalación nueva y conserva el valor guardado al actualizar. Desde **Preferencias → Integración con el sistema → Elegir CrabPDF como lector PDF…**, confirma el registro cuando haga falta. Windows abre **Aplicaciones predeterminadas** para que elijas el lector de **.pdf**. El lanzamiento al finalizar es opcional y empieza desmarcado.

Cada arquitectura conserva su identificador PDF, `CrabPDF.x64` o `CrabPDF.x86`. El instalador registra sus formatos y capacidades en HKCU, donde Windows comparte las claves de asociaciones entre procesos x86 y x64. Cada desinstalador retira únicamente las entradas de su arquitectura. Sigue disponible el registro de archivos por separado mediante **Abrir con** en Windows.

El helper que confirma el reemplazo incluye un manifiesto `asInvoker` y se ejecuta con los permisos del instalador por usuario, también en x86 bajo WOW64. [Detección de instaladores de Windows](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/user-account-control/architecture)

El payload contiene el mismo lector, PDFium, conversores y licencias que el ZIP portable, más los avisos de NSIS. No descarga componentes durante la instalación. El desinstalador conserva preferencias, marcas y archivos que no pertenecen a la distribución.

Para actualizar desde CrabPDF, abre **Ayuda → Buscar actualizaciones…**. La app descarga y verifica el instalador de la arquitectura en uso y lo abre en modo de actualización. El instalador espera a que CrabPDF se cierre y usa la ubicación y las opciones de integración registradas. Reemplaza los archivos del paquete y conserva el perfil y los archivos ajenos. Si el ejecutable sigue bloqueado, ofrece reintentar después de cerrar las demás ventanas.

Desde 0.8.5, si falla el registro después de que se confirman los archivos, el instalador conserva la preferencia anterior y deja la reparación pendiente. **Preferencias → Integración con el sistema → Reparar registro** vuelve a aplicar esa opción. Las instalaciones silenciosas devuelven el código 7 para ese estado.

El instalador manual también admite la carpeta de una instalación existente de la misma arquitectura. El SHA-256 de GitHub verifica la integridad de la descarga. La firma Authenticode se documenta por separado.

## Construir y comprobar

Prepara el entorno descrito en Desarrollo:

```powershell
./scripts/Build-Installer.ps1 -Architecture x64
./scripts/Build-Installer.ps1 -Architecture x86
./scripts/Test-Installer.ps1 -Architecture x64 -Installer artifacts/packages/crabpdf-0.8.6-win-x64-setup.exe
./scripts/Verify-Portable.ps1
```

Los constructores obtienen su versión de Cargo. `-SkipBuild` reutiliza una compilación existente y `-PortableDirectory` un paquete previamente generado.

Build-Installer verifica versión, arquitectura, ejecutable y hashes antes de crear un payload separado. Get-NSIS prepara NSIS 3.12 con tamaño y SHA-256 fijados, sin instalar herramientas globales. La CI conserva EXE, ZIP, hashes e informes de instalación.

Test-Installer usa una carpeta y un perfil de prueba. Comprueba instalación con y sin registro, reparación, recuperación de actualización, archivos bloqueados y desinstalación. Detiene el ensayo si detecta una instalación de la arquitectura que se va a probar. Usa `-PreviousInstaller` con el instalador público 0.8.2 verificado por hash para probar la actualización. Usa `-OtherArchitectureInstaller` en Windows x64 para comprobar que cada arquitectura puede desinstalarse mientras la otra sigue registrada.

## Firma y evidencia

Los instaladores públicos 0.8.6 tienen estado **NotSigned**. No hay un certificado de firma disponible ni se declara una certificación independiente de seguridad.

Para firmar se necesita una identidad válida de firma de código; `scripts/Sign-Windows.ps1` documenta los parámetros. El publicador admite exigir firma con `-RequireSignedInstaller`. No se sustituyen certificados reales por certificados que simulen confianza.

El [registro de publicación](releases/v0.8.6-publication.json) conserva tamaños, hashes, commit de origen y validación CI de ambas arquitecturas. El [informe 0.4.0](history/RELEASE_0_4_0.md) conserva el ensayo anterior de actualización entre versiones.

La revisión del asistente, Explorer, Configuración y el icono visible se registra por separado del ensayo silencioso. Consulta la [evidencia de 0.8.6](releases/v0.8.6-validation.json).
