import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, lstat, mkdir, readFile, readdir, stat, unlink, writeFile } from "node:fs/promises";
import path from "node:path";

const platforms = new Map([
  ["x86_64-pc-windows-msvc", "Windows x64"],
  ["i686-pc-windows-msvc", "Windows x86"],
  ["x86_64-unknown-linux-gnu", "Linux x64"],
  ["aarch64-apple-darwin", "macOS Apple Silicon"],
  ["x86_64-apple-darwin", "macOS Intel"],
]);
const identifier = /^[a-z0-9_-](?:[a-z0-9._-]{0,62}[a-z0-9_-])?$/;
const version = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const maxDownload = 512 * 1024 * 1024;
export const escape = (text) => text.replace(/[&<>"']/g, (char) => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
})[char]);

async function digest(filename) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(filename)) hash.update(chunk);
  return hash.digest("hex");
}

function card(entry) {
  const { code, name, description, version, assets, host_version, local_only } = entry;
  const targets = local_only ? "Instalación local" : assets.map(({ target }) => platforms.get(target)).join(", ");
  const codeControl = local_only
    ? `<code aria-label="Código reservado ${code}">${code}</code>`
    : `<code id="code-${code}" aria-label="Código de extensión ${code}">${code}</code>
      <button type="button" class="button secondary" hidden data-copy="code-${code}" data-copied="Código copiado." aria-describedby="copy-${code}" aria-label="Copiar código ${code}">Copiar código</button>
      <p id="copy-${code}" class="copy-status" role="status"></p>`;
  return `<article class="extension-entry">
    <div>
      <h3>${escape(name)}</h3>
      <p>${escape(description)}</p>
      <p class="extension-meta">${escape(targets)}<br>Paquete ${escape(version)} para CrabPDF ${escape(host_version)}</p>
    </div>
    <div class="extension-code">
      ${codeControl}
    </div>
  </article>`;
}

function group(id, title, cards, note = "") {
  if (cards.length === 0) return "";
  return `<section class="extension-group" aria-labelledby="${id}">
    <h2 id="${id}">${title}</h2>
    ${note}
    ${cards.map(card).join("\n")}
  </section>`;
}

const bundledNames = new Map([
  ["org.crabpdf.selection-info", "selection-info"],
  ["org.crabpdf.math-ocr", "math-ocr"],
  ["org.crabpdf.pomodoro", "pomodoro"],
]);

async function pruneArchives(output, files) {
  const folder = path.join(output, "extensions/packages");
  const entries = await readdir(folder, { withFileTypes: true }).catch((error) => {
    if (error.code !== "ENOENT") throw error;
    return [];
  });
  const current = new Set(files);
  for (const entry of entries) {
    if (!entry.isFile() || current.has("extensions/packages/" + entry.name)) continue;
    const stem = entry.name.replace(/-[a-f0-9]{12}\.zip$/, "");
    if (stem === entry.name) continue;
    const generated = [...bundledNames.values()].some((name) =>
      [...platforms.keys()].some((target) => stem === name + "-" + target));
    if (generated) await unlink(path.join(folder, entry.name));
  }
}

export async function buildExtensions(docs, repo, output) {
  const catalog = JSON.parse(await readFile(path.join(docs, "site/extensions.json"), "utf8"));
  const office = catalog.office ?? [];
  if (catalog.schema !== 1 || !Array.isArray(catalog.extensions) || !Array.isArray(office) ||
    catalog.extensions.length + office.length > 128) {
    throw new Error("Invalid extension catalog schema.");
  }
  const files = ["extensions/catalog-v1.json"];
  const codes = new Set();
  const ids = new Set();
  const preview = process.env.CRABPDF_CATALOG_PREVIEW === "1" && process.env.CI !== "true";
  const extensionFolder = path.join(output, "extensions");
  await mkdir(extensionFolder, { recursive: true });
  if (!(await lstat(extensionFolder)).isDirectory()) throw new Error("Invalid output directory for extensions.");
  const archiveFolder = path.join(extensionFolder, "packages");
  const archiveInfo = await lstat(archiveFolder).catch((error) => {
    if (error.code !== "ENOENT") throw error;
  });
  if (archiveInfo && !archiveInfo.isDirectory()) throw new Error("Invalid output directory for extension packages.");
  for (const entry of [...catalog.extensions, ...office]) {
    if (!/^[1-9]\d{5}$/.test(entry.code) || codes.has(entry.code) ||
      !identifier.test(entry.id) || ids.has(entry.id) || !version.test(entry.version) ||
      entry.api_version !== 1 || typeof entry.host_version !== "string" ||
      (entry.local_only !== undefined && entry.local_only !== true) ||
      typeof entry.name !== "string" || entry.name.trim().length === 0 || Buffer.byteLength(entry.name) > 120 ||
      typeof entry.description !== "string" || Buffer.byteLength(entry.description) > 2000) {
      throw new Error("Invalid or duplicate extension entry: " + entry.code);
    }
    codes.add(entry.code);
    ids.add(entry.id);
    if (entry.local_only === true) {
      if (!office.includes(entry) || (entry.assets?.length ?? 0) > 0 || (entry.example_targets?.length ?? 0) > 0) {
        throw new Error("Invalid local-only office package: " + entry.code);
      }
      continue;
    }
    const done = new Set();
    const assets = [];
    for (const asset of entry.assets ?? []) {
      if (!platforms.has(asset.target) || done.has(asset.target) ||
        typeof asset.file !== "string" || !asset.file.endsWith(".zip") || !identifier.test(asset.file.slice(0, -4)) ||
        !Number.isSafeInteger(asset.bytes) || asset.bytes < 1 || asset.bytes > maxDownload ||
        !/^[a-f0-9]{64}$/.test(asset.sha256) || !identifier.test(asset.release_tag ?? "")) {
        throw new Error("Invalid GitHub release asset for " + entry.code);
      }
      done.add(asset.target);
      assets.push(asset);
    }
    const prefix = bundledNames.get(entry.id);
    for (const target of entry.example_targets ?? []) {
      if (!prefix || !platforms.has(target) || done.has(target)) {
        throw new Error("Invalid target for bundled SDK example: " + target);
      }
      done.add(target);
      const source = path.join(repo, "artifacts/site-extensions", `${prefix}-${target}.zip`);
      const bytes = (await stat(source).catch((error) => {
        if (!preview || error.code !== "ENOENT") throw error;
        return { size: 0 };
      })).size;
      if (preview && bytes === 0) continue;
      if (bytes < 1 || bytes > maxDownload) throw new Error("Invalid size: " + source);
      const sha256 = await digest(source);
      const file = `${prefix}-${target}-${sha256.slice(0, 12)}.zip`;
      const relative = "extensions/packages/" + file;
      const destination = path.join(output, relative);
      await mkdir(path.dirname(destination), { recursive: true });
      await copyFile(source, destination);
      assets.push({ target, file, bytes, sha256 });
      files.push(relative);
    }
    if (assets.length === 0 && !preview) throw new Error("Missing assets for " + entry.code);
    entry.assets = assets;
    delete entry.example_targets;
  }
  const distributed = (entry) => !entry.local_only && entry.assets.length > 0;
  const published = [...catalog.extensions, ...office].filter(distributed);
  const json = JSON.stringify({ schema: catalog.schema, extensions: published }, null, 2) + "\n";
  if (Buffer.byteLength(json) > 256 * 1024) throw new Error("Extension catalog exceeds 256 KiB.");
  await writeFile(path.join(output, files[0]), json);
  await pruneArchives(output, files);
  const localNote = office.some((entry) => entry.local_only)
    ? '<p class="extension-group-note">Los paquetes de instalación local se preparan desde el repositorio. <a class="plain-link" href="../documentacion/extensiones.md">Ver instrucciones</a>.</p>'
    : "";
  const cards = group("office-tools", "Herramientas de oficina", office.filter((entry) => entry.local_only || distributed(entry)), localNote)
    + group("reader-tools", "Lectura y productividad", catalog.extensions.filter(distributed));
  return { files, cards: cards || "<p>El catálogo todavía no tiene paquetes.</p>" };
}
