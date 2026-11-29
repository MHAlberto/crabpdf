#!/usr/bin/env bash
# Run in a fresh Ubuntu 24.04 container, not on a user's installed system.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
version="$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)"
packages="$(realpath -- "${1:-$root/artifacts/packages}")"
deb="$packages/crabpdf-$version-ubuntu24.04-amd64.deb"
tarball="$packages/crabpdf-$version-linux-x64.tar.gz"
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
if dpkg-query -W crabpdf >/dev/null 2>&1 || test -e /opt/crabpdf; then
    echo "Usa un contenedor limpio. La prueba instala y elimina CrabPDF." >&2
    exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export XDG_RUNTIME_DIR="$work/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"
# Use an isolated existing PDF default. Neither package registration nor removal
# may rewrite the user's selection or claim the system installation for the TAR.
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
export XDG_DATA_DIRS="/usr/local/share:/usr/share"
mkdir -p "$XDG_DATA_HOME/applications" "$XDG_CONFIG_HOME"
cat > "$XDG_DATA_HOME/applications/crabpdf-test-reader.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Existing Test Reader
Exec=/usr/bin/true -- %F
MimeType=application/pdf;
EOF
cat > "$XDG_CONFIG_HOME/mimeapps.list" <<'EOF'
[Default Applications]
application/pdf=crabpdf-test-reader.desktop;
EOF
cp "$XDG_CONFIG_HOME/mimeapps.list" "$work/original-mimeapps.list"

apt-get update
apt-get install -y --no-install-recommends \
    "$deb" \
    python3 xvfb xauth dbus-x11 mesa-utils fonts-dejavu-core binutils libglib2.0-bin
test "$(dpkg-query -W -f '${Version}' crabpdf)" = "$version"
deb_desktop=/usr/share/applications/crabpdf.desktop
deb_icon=/usr/share/icons/hicolor/scalable/apps/crabpdf.svg
desktop-file-validate "$deb_desktop"
test -f "$deb_icon"
grep -Fx 'Exec=/usr/bin/crabpdf -- %F' "$deb_desktop"
grep -Fx 'MimeType=application/pdf;application/epub+zip;image/vnd.djvu;application/x-cbz;' "$deb_desktop"
grep -Eq '^application/pdf=.*crabpdf.desktop;' /usr/share/applications/mimeinfo.cache
cd /opt/crabpdf
sha256sum -c SHA256SUMS > "$root/artifacts/linux-installed-hashes.log"
./crabpdf --version
for binary in crabpdf libpdfium.so format-tools/mutool format-tools/mobitool; do
    linked="$(ldd "$binary")"
    printf '%s\n' "$linked"
    if grep -q 'not found' <<< "$linked"; then exit 1; fi
done
cp "$root/target/linux-bookworm/release/examples/package_smoke" /opt/crabpdf/package_smoke
cd "$root"
python3 scripts/New-UnixFormatSamples.py
unset RUST_READER_PDFIUM CRABPDF_FORMAT_TOOLS
export LIBGL_ALWAYS_SOFTWARE=1
for sample in book.pdf book.epub book.djvu comic.cbz; do
    mime="$(gio info --attributes=standard::content-type "$root/artifacts/unix-format-samples/$sample" \
        | sed -n 's/^  standard::content-type: //p')"
    test -n "$mime"
    printf 'GIO detected %s as %s\n' "$sample" "$mime"
    gio mime "$mime" | grep -Eq '^[[:space:]]+crabpdf\.desktop$'
    output="$root/artifacts/validation/linux-x64/${sample//./-}"
    CRABPDF_DATA_DIR="$output/data" xvfb-run -a dbus-run-session -- \
        /opt/crabpdf/package_smoke "$output" "$root/artifacts/unix-format-samples/$sample"
done
update-desktop-database "$XDG_DATA_HOME/applications"
check_default() {
    grep -Fx 'Default application for “application/pdf”: crabpdf-test-reader.desktop' \
        < <(LC_ALL=C.UTF-8 gio mime application/pdf)
    cmp "$work/original-mimeapps.list" "$XDG_CONFIG_HOME/mimeapps.list"
}

first="$work/-Primer libro π.pdf"
second="$work/Segundo libro con espacios Ω.pdf"
cp "$root/artifacts/unix-format-samples/book.pdf" "$first"
cp "$root/artifacts/unix-format-samples/book.pdf" "$second"

# Launch the packaged binary through GIO, which reads and expands the same
# desktop entries as GTK file managers. The profile proves both tabs opened.
launch_documents() {
    local mode="$1" launcher="$2" label="$3"
    local config="$XDG_CONFIG_HOME/$label.toml"
    printf 'theme = "dark"\nrestore_session = false\n' > "$config"
    RUST_READER_CONFIG="$config" CRABPDF_DATA_DIR="$work/$label" \
        xvfb-run -a dbus-run-session -- python3 - "$mode" "$launcher" "$config" "$first" "$second" <<'PY'
import pathlib, subprocess, sys, time, tomllib

mode, launcher, config, *paths = sys.argv[1:]
args = ["gio", "launch", launcher] if mode == "desktop" else [launcher, "--"]
process = subprocess.Popen([*args, *paths])
try:
    for _ in range(150):
        with pathlib.Path(config).open("rb") as reader:
            profile = tomllib.load(reader)
        if [tab["path"] for tab in profile.get("session", [])] == paths:
            assert profile["theme"] == "dark", profile["theme"]
            assert set(item["path"] for item in profile["library"]) == set(paths)
            break
        if process.poll() not in (None, 0) or (mode == "direct" and process.poll() == 0):
            raise SystemExit(f"Launcher exited before opening both tabs: {process.returncode}")
        time.sleep(0.2)
    else:
        raise SystemExit(f"Desktop launch did not open both tabs: {profile}")
finally:
    if mode == "direct" and process.poll() is None:
        process.terminate()
        process.wait(timeout=10)
PY
}

check_default
gio mime application/pdf | grep -Fx '	crabpdf.desktop'
launch_documents desktop "$deb_desktop" deb-profile
check_default

tar_location="$work/CrabPDF portátil 50% α"
mkdir "$tar_location"
tar -xzf "$tarball" \
    -C "$tar_location" --strip-components=1
portable="$tar_location/crabpdf"
portable_desktop="$XDG_DATA_HOME/applications/crabpdf-portable.desktop"
portable_icon="$XDG_DATA_HOME/icons/hicolor/scalable/apps/crabpdf-portable.svg"
launch_documents direct "$portable" tar-no-integration
xvfb-run -a dbus-run-session -- \
    "$root/target/linux-bookworm/release/examples/instance_smoke" \
    "$portable" "$work/instance-profile" "$first"
test ! -e "$portable_desktop"
test ! -e "$portable_icon"
mkdir "$work/minimal-path"
ln -s "$(command -v update-desktop-database)" "$work/minimal-path/"
PATH="$work/minimal-path" "$portable" --register-integration
grep -Fx 'MimeType=application/pdf;application/epub+zip;' "$portable_desktop"
"$portable" --register-integration
grep -Fx 'MimeType=application/pdf;application/epub+zip;image/vnd.djvu;application/x-cbz;' "$portable_desktop"
desktop-file-validate "$portable_desktop"
test -f "$portable_icon"
test -f "$deb_desktop"
grep -Eq '^application/pdf=.*crabpdf-portable.desktop;' "$XDG_DATA_HOME/applications/mimeinfo.cache"
gio mime application/pdf | grep -Fx '	crabpdf-portable.desktop'
check_default
launch_documents desktop "$portable_desktop" tar-profile
cp "$XDG_CONFIG_HOME/tar-profile.toml" "$work/original-tar-profile.toml"
"$portable" --remove-integration
"$portable" --remove-integration
test ! -e "$portable_desktop"
test ! -e "$portable_icon"
test -f "$XDG_DATA_HOME/applications/crabpdf-test-reader.desktop"
cmp "$work/original-tar-profile.toml" "$XDG_CONFIG_HOME/tar-profile.toml"
test -f "$first"
test -f "$second"
if grep -qF 'crabpdf-portable.desktop' "$XDG_DATA_HOME/applications/mimeinfo.cache"; then
    echo "El registro portable sigue en la caché XDG." >&2
    exit 1
fi
test -f "$deb_desktop"
check_default

rm -- /opt/crabpdf/package_smoke
apt-get purge -y crabpdf
test ! -e /opt/crabpdf/crabpdf
test ! -e "$deb_desktop"
test ! -e "$deb_icon"
test ! -e /usr/bin/crabpdf
if grep -qF 'crabpdf.desktop' /usr/share/applications/mimeinfo.cache; then
    echo "El registro DEB sigue en la caché XDG." >&2
    exit 1
fi
check_default

python3 - "$version" "$packages" <<'PY'
import hashlib, json, os, pathlib, sys
version, output = sys.argv[1:]
output = pathlib.Path(output)
assets = []
for name in (f"crabpdf-{version}-linux-x64.tar.gz", f"crabpdf-{version}-ubuntu24.04-amd64.deb"):
    path = output / name
    with path.open("rb") as package:
        digest = hashlib.file_digest(package, "sha256").hexdigest()
    assets.append({"name": name, "bytes": path.stat().st_size, "sha256": digest})
report = {"version": version, "target": "x86_64-unknown-linux-gnu",
          "build_commit": os.environ["CRABPDF_BUILD_COMMIT"],
          "application_source_tag": None if os.environ.get("CRABPDF_RELEASE_CANDIDATE") == "true" else "v" + version,
          "builder": "Rust 1.96.0 on Debian 12 / glibc 2.36", "installed_on": "Ubuntu 24.04 clean container",
          "package_hashes_verified": True, "dependency_resolution_verified": True,
          "native_gui_formats_passed": ["PDF", "EPUB", "DjVu", "CBZ"],
          "gui_environment": "Xvfb and Mesa software rendering",
          "instance_forwarding": ["relative Unicode paths", "isolated profiles",
                                  "independent window", "recovery after abrupt termination"],
          "desktop_integration": {
              "validator": "desktop-file-validate",
              "launcher": "GIO desktop entry; multi-file launch via %F",
              "deb": ["installed", "MIME cache populated by dpkg trigger",
                      "GIO advertised the package for the detected PDF, EPUB, DjVu and CBZ types",
                      "two Unicode PDF tabs opened", "purged with owned resources removed"],
              "tar": ["portable before opt-in", "user registered in an isolated XDG profile",
                      "MIME types filtered with external converters absent",
                      "two Unicode PDF tabs opened from a path with spaces and a percent sign",
                      "unregistered twice without removing other entries or reader profile"],
              "previous_pdf_default_preserved": True,
              "desktop_manager_ui_observed": False,
          },
          "assets": assets}
(output / f"crabpdf-{version}-linux-validation.json").write_text(json.dumps(report, indent=2) + "\n")
PY
