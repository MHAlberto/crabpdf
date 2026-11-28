#!/usr/bin/env bash
# Run inside Ubuntu 24.04 (or a compatible Linux container) after building with Rust 1.96.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(awk -F '"' '/^version = "/ { print $2; exit }' "$root/Cargo.toml")"
binary="$root/artifacts/crabpdf-linux-x64"
native="$root/native/linux-x64"
bundle="$native/pdfium-7881-linux-x64"
format_tools="$native/format-tools"
licenses="$root/artifacts/linux-rust-licenses"
output="${1:-$root/artifacts/packages}"
output="$(realpath -m -- "$output")"
case "$output" in "$root"/*) ;; *) echo 'La salida debe quedar dentro del proyecto.' >&2; exit 1 ;; esac

for command in readelf dpkg-deb desktop-file-validate sha256sum tar; do
    command -v "$command" >/dev/null || { echo "Falta $command" >&2; exit 1; }
done
test -f "$binary" && test -f "$native/libpdfium.so" && test -d "$licenses" || {
    echo 'Faltan el binario Linux, PDFium o los textos de licencia Rust (Export-RustLicenses.py).' >&2
    exit 1
}
test -f "$format_tools/mutool" && test -f "$format_tools/mobitool" &&
    test -f "$format_tools/provenance.json" || {
    echo 'Faltan los decodificadores Linux (Build-LinuxFormatTools.sh).' >&2; exit 1;
}
test "$(readelf -h "$binary" | awk '/Machine:/ { print $2 }')" = Advanced || {
    echo 'El ejecutable no es ELF x86_64.' >&2; exit 1;
}
test "$(readelf -h "$native/libpdfium.so" | awk '/Machine:/ { print $2 }')" = Advanced || {
    echo 'PDFium no es ELF x86_64.' >&2; exit 1;
}
grep -Eq '"build": *"7881"' "$native/pdfium-provenance.json"
expected="$(sed -n 's/.*"archive_sha256": *"\([^"]*\)".*/\1/p' "$native/pdfium-provenance.json")"
actual="$(sha256sum "$native/pdfium-linux-x64.tgz" | cut -d ' ' -f 1)"
test -n "$expected" && test "$expected" = "$actual" &&
    cmp -s "$native/libpdfium.so" "$bundle/lib/libpdfium.so" || {
    echo 'PDFium no coincide con el archivo verificado.' >&2; exit 1;
}
for tool in mutool mobitool; do
    test "$(readelf -h "$format_tools/$tool" | awk '/Machine:/ { print $2 }')" = Advanced || {
        echo "Arquitectura incorrecta: $tool" >&2; exit 1;
    }
    expected="$(sed -n "s/.*\"${tool}_sha256\": *\"\([^\"]*\)\".*/\1/p" "$format_tools/provenance.json")"
    actual="$(sha256sum "$format_tools/$tool" | cut -d ' ' -f 1)"
    test -n "$expected" && test "$expected" = "$actual" || {
        echo "Hash incorrecto: $tool" >&2; exit 1;
    }
done

mkdir -p "$output"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
name="crabpdf-$version-linux-x64"
app="$work/$name"
mkdir -p "$app/pdfium-licenses" "$app/rust-licenses"
mkdir -p "$app/format-tools"
cp "$binary" "$app/crabpdf"
chmod 755 "$app/crabpdf"
cp "$native/libpdfium.so" "$app/libpdfium.so"
cp "$root/LICENSE" "$app/LICENSE"
cp "$root/assets/crabpdf-logo.svg" "$app/crabpdf-logo.svg"
cp "$root/docs/THIRD_PARTY_NOTICES.md" "$app/THIRD_PARTY_NOTICES.md"
cp "$root/docs/dependencies.csv" "$app/dependencies.csv"
cp "$root/docs/FORMATS_AND_ANNOTATIONS.md" "$app/FORMATS_AND_ANNOTATIONS.md"
cp -a "$licenses/." "$app/rust-licenses/"
cp -a "$root/docs/licenses-upstream" "$app/licenses-upstream"
cp "$bundle/LICENSE" "$app/pdfium-licenses/LICENSE"
cp -a "$bundle/licenses" "$app/pdfium-licenses/licenses"
cp "$native/pdfium-provenance.json" "$app/pdfium-licenses/provenance.json"
cp -a "$format_tools/." "$app/format-tools/"
cat > "$app/INSTALL-LINUX.md" <<'EOF'
# CrabPDF __VERSION__ para Linux x86_64

Ejecutar `./crabpdf` en un escritorio X11 o Wayland. Conservar `libpdfium.so` y
`format-tools/` junto al ejecutable. El tar incluye MuPDF 1.28.5 y libmobi 0.12,
pero requiere bibliotecas gráficas y OpenSSL 3 del sistema. Para DjVu, CHM,
cómics y otros archivos comprimidos, instalar las herramientas del sistema.
En Ubuntu 24.04/Mint 22:

```sh
sudo apt update
sudo apt install djvulibre-bin 7zip
```

El paquete `.deb` declara estas dependencias y las resuelve al instalarse con `apt`.
El DEB anuncia PDF, EPUB, DjVu y CBZ. Para abrir CBR manualmente en Ubuntu,
instala también el complemento 7zip-rar desde Multiverse.
Otros sistemas pueden usar nombres distintos para `ddjvu`, `djvutoxml` y `7z`.
Los documentos se procesan localmente.

## Integración opcional del TAR

Desde la carpeta extraída, ejecuta:

```sh
./crabpdf --register-integration
```

El registro para tu usuario añade CrabPDF portátil a «Abrir con» según los
decodificadores disponibles. Requiere `update-desktop-database` (paquete
`desktop-file-utils`) para actualizar la caché. Para PDF predeterminado, usa
«Abrir con» en tu gestor de archivos y elige recordarlo. Si mueves la carpeta,
elimina el registro desde la ubicación anterior y regístralo de nuevo.

Para quitar la entrada e icono de esa copia sin borrar tus documentos o
preferencias:

```sh
./crabpdf --remove-integration
```

Ejecutar `./crabpdf` normalmente mantiene el modo portátil.
Esta es una versión de desarrollo __VERSION__, no la paridad 1.0 de SumatraPDF.
EOF
sed -i "s/__VERSION__/$version/g" "$app/INSTALL-LINUX.md"
(
    cd "$app"
    find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS
)
tar -czf "$output/$name.tar.gz" -C "$work" "$name"

deb="$work/deb"
mkdir -p "$deb/DEBIAN" "$deb/opt/crabpdf" "$deb/usr/bin" \
    "$deb/usr/share/applications" "$deb/usr/share/icons/hicolor/scalable/apps"
cp -a "$app/." "$deb/opt/crabpdf/"
cat > "$deb/usr/bin/crabpdf" <<'EOF'
#!/bin/sh
exec /opt/crabpdf/crabpdf "$@"
EOF
chmod 755 "$deb/usr/bin/crabpdf"
cp "$root/assets/crabpdf-logo.svg" "$deb/usr/share/icons/hicolor/scalable/apps/crabpdf.svg"
# Ubuntu's DFSG 7zip needs its optional Multiverse plugin to expand RAR.
# Keep the DEB installable with Universe and only announce its guaranteed formats.
sed '/^MimeType=/s|application/x-cbr;||' "$root/installer/linux/crabpdf.desktop" \
    > "$deb/usr/share/applications/crabpdf.desktop"
desktop-file-validate "$deb/usr/share/applications/crabpdf.desktop"
cat > "$deb/DEBIAN/control" <<EOF
Package: crabpdf
Version: $version
Architecture: amd64
Maintainer: CrabPDF contributors <noreply@github.com>
Depends: libc6 (>= 2.36), libssl3t64, libegl1, libgl1, libgl1-mesa-dri, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxinerama1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libdbus-1-3, desktop-file-utils, shared-mime-info, hicolor-icon-theme, djvulibre-bin, 7zip, curl, pkexec
Section: graphics
Priority: optional
Homepage: https://github.com/MHAlberto/crabpdf
Description: Local document reader built with Rust and PDFium
 CrabPDF reads PDFs and imports several other document formats locally.
 This is a development release toward SumatraPDF feature parity.
EOF
dpkg-deb --build --root-owner-group "$deb" "$output/crabpdf-$version-ubuntu24.04-amd64.deb" >/dev/null
sha256sum "$output/$name.tar.gz" "$output/crabpdf-$version-ubuntu24.04-amd64.deb"
