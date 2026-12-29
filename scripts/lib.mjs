// Small helpers the scripts share. No dependencies.
import { spawn } from "node:child_process";
import { readdir } from "node:fs/promises";
import { join, relative, sep } from "node:path";

export const root = join(import.meta.dirname, "..");
/** Where Cargo builds. */
export const cargoTarget = process.env.CARGO_TARGET_DIR ?? join(root, "target");
const local = join(root, "node_modules", ".bin");

/** Runs a command, with our own tools on the PATH; resolves to its exit code and output. */
export function run(command, { env = {}, inherit = false } = {}) {
  const started = performance.now();
  const path = [local, process.env.PATH].join(process.platform === "win32" ? ";" : ":");
  return new Promise((resolve) => {
    // A shell, since on Windows the tools are .cmd files. Commands are fixed strings of ours.
    const child = spawn(command, {
      cwd: root,
      shell: true,
      stdio: inherit ? "inherit" : ["ignore", "pipe", "pipe"],
      env: { ...process.env, PATH: path, Path: path, ...env },
    });
    let output = "";
    const collect = (chunk) => (output += chunk);
    child.stdout?.on("data", collect);
    child.stderr?.on("data", collect);
    child.on("close", (code) => {
      resolve({ code: code ?? 1, output, seconds: (performance.now() - started) / 1000 });
    });
  });
}

/** Every file below a folder of the repository, as paths with forward slashes from its root. */
export async function filesBelow(folder) {
  const entries = await readdir(join(root, folder), { recursive: true, withFileTypes: true });
  return entries
    .filter((entry) => entry.isFile())
    .map((entry) => relative(root, join(entry.parentPath, entry.name)).split(sep).join("/"))
    .sort();
}

/** Rust or TypeScript with its comments blanked, line for line: what is commented out is gone. Texts stay as they are. */
export function withoutComments(source) {
  const blank = (text) => text.replace(/[^\n]/g, " ");
  // What may hold a comment's sign without being one comes first: texts, and a quote as a character.
  const parts =
    /(?<![\w])b?r(#*)"[^]*?"\1|"(?:\\[^]|[^"\\])*"|'(?:\\[^']+|\\'|[^'\\\n])'|\/\/[^\n]*|\/\*/g;
  let out = "";
  let at = 0;
  for (let part = parts.exec(source); part; part = parts.exec(source)) {
    out += source.slice(at, part.index);
    let end = parts.lastIndex;
    if (part[0] === "/*") {
      // Rust's may hold others.
      for (let depth = 1; depth > 0 && end < source.length; end += 1) {
        const two = source.slice(end, end + 2);
        if (two === "/*" || two === "*/") {
          depth += two === "/*" ? 1 : -1;
          end += 1;
        }
      }
    }
    const text = source.slice(part.index, end);
    out += part[0].startsWith("/") ? blank(text) : text;
    at = end;
    parts.lastIndex = end;
  }
  return out + source.slice(at);
}

export function fail(message) {
  console.error(message);
  process.exitCode = 1;
}
