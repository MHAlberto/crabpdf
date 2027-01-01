#!/usr/bin/env python3
"""Relocate DjVu/7-Zip and their non-system dylibs, preserving exact source provenance."""
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parent.parent
target = Path(sys.argv[1]).resolve()
architecture = sys.argv[2]
if root not in target.parents:
    raise SystemExit("Tool destination must be inside the workspace")
sources = root / "artifacts/mac-system-tool-sources" / architecture
sources.mkdir(parents=True, exist_ok=True)
licenses = target / "licenses"
licenses.mkdir()
pending = []
copied = {}
formulae = {}
def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()
def copy_published_libtiff(destination, expected_hash):
    # This archive contains the original libtiff 4.7.2 tarball. Keep both the
    # publication digest and the current Homebrew formula digest as checks.
    release = "v0.8.2"
    bundle = "crabpdf-0.8.2-mac-x64-system-tool-sources"
    filename = bundle + ".zip"
    record = json.loads((root / "docs/releases/v0.8.2-publication.json").read_text(encoding="utf-8"))
    asset = next(item for item in record["assets"] if item["name"] == filename)
    url = f"https://github.com/MHAlberto/crabpdf/releases/download/{release}/{filename}"
    if asset["url"] != url or not 0 < asset["bytes"] <= 64 * 1024 * 1024:
        raise RuntimeError("Invalid published libtiff source bundle")
    with tempfile.TemporaryDirectory(dir=sources) as temporary:
        source_bundle = Path(temporary) / filename
        subprocess.run([
            "curl", "--disable", "--fail", "--silent", "--show-error", "--location",
            "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "10",
            "--max-time", "80", "--max-filesize", str(asset["bytes"]), "--retry", "2",
            "--output", str(source_bundle), url,
        ], check=True)
        if source_bundle.stat().st_size != asset["bytes"] or sha(source_bundle) != asset["sha256"]:
            raise RuntimeError("Published libtiff source bundle does not match its digest")
        with zipfile.ZipFile(source_bundle) as zipped:
            entry = zipped.getinfo(f"{bundle}/libtiff-4.7.2-tiff-4.7.2.tar.gz")
            if not 0 < entry.file_size <= 16 * 1024 * 1024:
                raise RuntimeError("Invalid libtiff archive size")
            extracted = Path(temporary) / "libtiff.tar.gz"
            with zipped.open(entry) as input_file, extracted.open("wb") as output_file:
                shutil.copyfileobj(input_file, output_file)
        if sha(extracted) != expected_hash:
            raise RuntimeError("Published libtiff source differs from the installed Homebrew formula")
        shutil.copy2(extracted, destination)
    print("Recovered verified libtiff 4.7.2 sources from CrabPDF v0.8.2.", flush=True)
    return url


MACH_O_MAGICS = (
    b"\xcf\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xce",
    b"\xca\xfe\xba\xbe",
    b"\xbe\xba\xfe\xca",
)


def is_mach_o(path):
    with path.open("rb") as stream:
        return stream.read(4) in MACH_O_MAGICS


def resolve_mach_o(source):
    source = Path(source).resolve(strict=True)
    if is_mach_o(source):
        return source
    # Skip the shebang line (#!) so we never resolve /bin/sh or /usr/bin/env
    # (which are SIP-protected Mach-O binaries on macOS).
    lines = source.read_text(encoding="utf-8", errors="ignore").splitlines()
    body = "\n".join(line for line in lines if not line.startswith("#!"))
    for match in re.finditer(r'["\']?(/[^\s"\']+)["\']?', body):
        candidate = Path(match.group(1))
        if candidate.is_file():
            resolved = candidate.resolve(strict=True)
            if "/Cellar/" in str(resolved) and is_mach_o(resolved):
                return resolved
    cellar = re.match(r"(.*/Cellar/[^/]+/[^/]+)/", str(source))
    if cellar:
        libexec = Path(cellar[1]) / "libexec"
        if libexec.is_dir():
            for candidate in sorted(libexec.rglob("*")):
                if candidate.is_file() and candidate.name == source.name:
                    resolved = candidate.resolve(strict=True)
                    if is_mach_o(resolved):
                        return resolved
    raise RuntimeError(f"Expected a Mach-O executable or library: {source}")


def enqueue(source, name=None):
    source = resolve_mach_o(source)
    name = name or source.name
    if name in copied:
        if copied[name] != source:
            raise RuntimeError(f"Conflicting library basename: {name}")
        return name
    copied[name] = source
    shutil.copyfile(source, target / name)
    (target / name).chmod(0o755)
    pending.append((source, target / name))
    match = re.search(r"/Cellar/([^/]+)/([^/]+)/", str(source))
    if not match:
        raise RuntimeError(f"Expected a traceable Homebrew component: {source}")
    formulae[match[1]] = match[2]
    return name

for command, name in (("7zz", "7z"), ("ddjvu", "ddjvu"), ("djvutoxml", "djvutoxml")):
    found = shutil.which(command)
    if not found:
        raise RuntimeError(f"Missing build-time tool: {command}")
    enqueue(found, name)
while pending:
    source, destination = pending.pop()
    linked = subprocess.check_output(["otool", "-L", str(source)], text=True)
    load_commands = subprocess.check_output(["otool", "-l", str(source)], text=True)
    run_paths = re.findall(r"cmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset \d+\)", load_commands)
    for line in linked.splitlines()[1:]:
        dep = line.strip().split(" (")[0]
        if dep.startswith(("/usr/lib/", "/System/Library/")):
            continue
        if source.suffix == ".dylib" and Path(dep).name == source.name:
            continue
        if dep.startswith("@loader_path/"):
            resolved = source.parent / dep.removeprefix("@loader_path/")
        elif dep.startswith("@rpath/"):
            # Homebrew dylibs can refer to sibling libraries through @rpath.
            # Resolve declared paths plus the component's own library directory;
            # refuse ambiguous versions instead of copying an arbitrary match.
            candidates = [source.parent / dep.removeprefix("@rpath/")]
            for run_path in run_paths:
                if run_path.startswith("@loader_path/"):
                    base = source.parent / run_path.removeprefix("@loader_path/")
                elif run_path == "@loader_path":
                    base = source.parent
                elif run_path.startswith("/"):
                    base = Path(run_path)
                else:
                    continue
                candidates.append(base / dep.removeprefix("@rpath/"))
            matches = {item.resolve() for item in candidates if item.is_file()}
            if len(matches) != 1:
                raise RuntimeError(f"Unresolved or ambiguous run-path dependency: {source}: {dep}: {matches}")
            resolved = matches.pop()
        elif dep.startswith("/"):
            resolved = Path(dep)
        else:
            raise RuntimeError(f"Unresolved dependency: {source}: {dep}")
        name = enqueue(resolved)
        subprocess.run(["install_name_tool", "-change", dep, "@loader_path/" + name, str(destination)], check=True)
    if source.suffix == ".dylib":
        subprocess.run(["install_name_tool", "-id", "@loader_path/" + destination.name, str(destination)], check=True)

records = []
for formula, installed in sorted(formulae.items()):
    info = json.loads(subprocess.check_output(["brew", "info", "--json=v2", formula], text=True))["formulae"][0]
    expected = info["versions"]["stable"] + ("_" + str(info["revision"]) if info["revision"] else "")
    if installed != expected:
        raise RuntimeError(f"Source metadata differs from installed {formula}: {installed} vs {expected}")
    stable = info["urls"]["stable"]
    cached = Path(subprocess.check_output(["brew", "--cache", "--build-from-source", formula], text=True).strip())
    filename = f"{formula}-{installed}-{cached.name.split('--')[-1]}"
    archive = sources / filename
    recovered_from = None
    if not cached.is_file() or sha(cached) != stable["checksum"]:
        # Homebrew handles upstream mirrors and verifies the formula's source hash.
        has_backup = formula == "libtiff" and installed == "4.7.2"
        try:
            subprocess.run(["brew", "fetch", "--build-from-source", formula], check=True,
                           timeout=45 if has_backup else None)
        except (subprocess.TimeoutExpired, subprocess.CalledProcessError):
            if not has_backup:
                raise
            recovered_from = copy_published_libtiff(archive, stable["checksum"])
    if recovered_from is None:
        if sha(cached) != stable["checksum"]:
            raise RuntimeError(f"Source hash mismatch: {formula}")
        shutil.copy2(cached, archive)
    (sources / f"{formula}.json").write_text(json.dumps(info, indent=2) + "\n")
    cellar = Path(subprocess.check_output(["brew", "--cellar", formula], text=True).strip()) / installed
    recipe = cellar / ".brew" / f"{formula}.rb"
    if recipe.is_file():
        shutil.copy2(recipe, sources / f"{formula}.rb")
    license_dir = licenses / formula
    license_dir.mkdir()
    total = 0
    if tarfile.is_tarfile(archive):
        with tarfile.open(archive) as package:
            for index, member in enumerate(package.getmembers()):
                leaf = Path(member.name).name
                if not member.isfile() or not re.search(r"LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE", leaf, re.I):
                    continue
                if member.size > 1024 * 1024:
                    raise RuntimeError("Oversized license text")
                total += member.size
                if total > 10 * 1024 * 1024:
                    raise RuntimeError("License text bound exceeded")
                with package.extractfile(member) as stream:
                    (license_dir / f"{index}-{leaf}").write_bytes(stream.read())
    # sevenzip's source is a .tar.xz on Homebrew. Retain its complete archive and
    # recipe even if an upstream source format changes in a future formula.
    record = {"formula": formula, "version": installed, "license": info["license"],
              "source_url": stable["url"], "source_file": filename,
              "source_sha256": sha(archive), "recipe": f"{formula}.rb"}
    if recovered_from is not None:
        record["retrieved_from"] = recovered_from
    records.append(record)
report = {"components": records, "bundled_files": sorted(copied),
          "note": "Library paths relocated with install_name_tool; bundle hashes are recorded after ad-hoc signing."}
(target / "system-tools-provenance.json").write_text(json.dumps(report, indent=2) + "\n")
(sources / "provenance.json").write_text(json.dumps(report, indent=2) + "\n")
version = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M)[1]
output = root / "artifacts/packages" / f"crabpdf-{version}-mac-{architecture}-system-tool-sources.zip"
output.parent.mkdir(parents=True, exist_ok=True)
with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_STORED) as archive:
    for file in sorted(sources.iterdir()):
        archive.write(file, f"{output.stem}/{file.name}")
print(f"Bundled {len(copied)} system tools/libraries with {len(records)} corresponding source archives")
