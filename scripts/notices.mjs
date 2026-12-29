// The licences of what others made and we hand out inside the program, in one text: Rust's crates and its standard
// library, the pages' packages and the WebView2 loader. The fonts' have files of their own.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { root } from "./lib.mjs";

const LICENCE = /^(licen[cs]e|copying|unlicense)/i;
const BESIDE = /^(notice|copyright)/i;
const ours = (name) => join(root, "src-tauri/licences", name);
/** Packages that come without the text of their licence, and where that is. */
const ELSEWHERE = {
  // From their repositories.
  "ts-rs": () => ours("ts-rs.txt"),
  "webview2-com": () => ours("webview2-com.txt"),
  "webview2-com-sys": () => ours("webview2-com.txt"),
  // Another package of the same authors, under the same licence, has it.
  "alloc-stdlib": (crates) => folder(crates, "alloc-no-stdlib"),
  selectors: (crates) => folder(crates, "cssparser"),
};

const folder = (crates, name) => {
  const found = crates.find((crate) => crate.name === name);
  if (!found) throw new Error(`There is no ${name} to take a licence from.`);
  return join(dirname(found.manifest_path), "LICENSE");
};

/** The crates that end up in the program for a target: not what only builds it. */
function crates(target) {
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--filter-platform", target],
      { cwd: root, encoding: "utf8", maxBuffer: 2 ** 28, stdio: ["ignore", "pipe", "inherit"] },
    ),
  );
  const packages = new Map(metadata.packages.map((each) => [each.id, each]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const found = new Set([metadata.packages.find(({ name }) => name === "rumterm-overlay").id]);
  // A set also goes over what is added on the way.
  for (const id of found) {
    for (const { pkg, dep_kinds } of nodes.get(id).deps) {
      const macro = packages.get(pkg).targets.some(({ kind }) => kind.includes("proc-macro"));
      if (!macro && dep_kinds.some(({ kind }) => kind === null)) found.add(pkg);
    }
  }
  // Ours have no source.
  return [...found].map((id) => packages.get(id)).filter(({ source }) => source);
}

/** The packages the pages are built from: package.json's `dependencies`, and what those need. */
function pagePackages() {
  const found = new Map();
  const add = (manifest) => {
    const { name, version, license, dependencies = {} } = JSON.parse(readFileSync(manifest));
    if (manifest !== join(root, "package.json")) {
      if (found.has(manifest)) return;
      found.set(manifest, { name, version, license, manifest_path: manifest });
    }
    for (const needed of Object.keys(dependencies)) {
      const places = createRequire(manifest).resolve.paths(needed);
      const place = places.map((each) => join(each, needed, "package.json")).find(existsSync);
      if (!place) throw new Error(`${needed}, which ${name} needs, isn't installed.`);
      // pnpm puts what a package needs beside its real place.
      add(realpathSync(place));
    }
  };
  add(join(root, "package.json"));
  // The fonts aren't code: their licences are handed out by themselves.
  return [...found.values()].filter(({ name }) => !name.startsWith("@fontsource"));
}

function texts(each, all) {
  const place = dirname(each.manifest_path);
  const files = readdirSync(place, { withFileTypes: true }).filter((file) => file.isFile());
  const named = (pattern) =>
    files.filter(({ name }) => pattern.test(name)).map(({ name }) => join(place, name));
  const licences = named(LICENCE);
  if (licences.length === 0) {
    const elsewhere = ELSEWHERE[each.name];
    if (!elsewhere) {
      throw new Error(
        `${each.name} ${each.version} (${each.license}) comes without the text of its licence: ` +
          "add that to src-tauri/licences and to ELSEWHERE in scripts/notices.mjs.",
      );
    }
    licences.push(elsewhere(all));
  }
  return [...licences, ...named(BESIDE)].map(read);
}

const read = (file) =>
  readFileSync(file, "utf8")
    .replace(/^\uFEFF/, "")
    .replace(/\r\n?/g, "\n");

/** Rust's own page about its standard library, without the markup. */
function standardLibrary() {
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" });
  const page = read(join(sysroot.trim(), "share/doc/rust/COPYRIGHT-library.html"));
  return page
    .replace(/<(head|style)\b[^]*?<\/\1>/g, "")
    .replace(/<[^>]*>/g, "")
    .replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(Number(code)))
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&amp;/g, "&")
    .replace(/[ \t]+$/gm, "")
    .replace(/\n{3,}/g, "\n\n");
}

/** The whole text. What the screens are made of is told beside them on the site: they aren't part of the program. */
export function notices(target) {
  const linked = crates(target);
  // The same text is there once, under all that it is for.
  const byText = new Map();
  for (const each of [...linked, ...pagePackages()]) {
    for (const text of texts(each, linked)) {
      const key = text.replace(/\s+/g, " ").trim();
      if (!byText.has(key)) byText.set(key, { text: text.trim(), names: new Set() });
      byText.get(key).names.add(`${each.name} ${each.version}`);
    }
  }
  const parts = [...byText.values()].map(({ text, names }) => [[...names].sort().join(", "), text]);
  parts.sort(([one], [other]) => (one < other ? -1 : 1));
  parts.push(["Microsoft Edge WebView2 SDK", read(ours("webview2-sdk.txt")).trim()]);

  parts.push(["The Rust standard library", standardLibrary().trim()]);

  // What the MPL asks of whoever hands out a program with such files in it.
  const mpl = linked.filter(({ license }) => /\bMPL-2\.0\b/.test(license));
  const sources = mpl.map(({ name, version }) => `https://crates.io/crates/${name}/${version}`);
  parts.unshift([
    "Source code under the Mozilla Public License 2.0",
    `These libraries are used unchanged. Their source code can be had at:\n\n${sources.sort().join("\n")}`,
  ]);

  const line = "=".repeat(80);
  const intro =
    "RumTerm Overlay contains the work of others. These are their notices and licences.";
  const body = parts.map(([names, text]) => `${line}\n${names}\n${line}\n\n${text}\n`);
  // Windows' line ends, for its Notepad.
  return [intro, ...body].join("\n").replace(/\n/g, "\r\n");
}
