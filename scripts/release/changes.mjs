// What changed since the last release, with that first where an attack on the build would hide.
import { printable } from "./tools.mjs";

/** The first that fits counts. */
const FIRST = [
  ["The key players trust", /^src-tauri\/update-key\.pub$/],
  ["GitHub's workflows", /^\.github\//],
  [
    "Dependencies",
    /(^|\/)node_modules\/|(^|\/)(pnpm-lock\.yaml|pnpm-workspace\.yaml|package\.json|\.npmrc|\.pnpmfile\.[cm]?js|Cargo\.(toml|lock)|deny\.toml|rust-toolchain(\.toml)?)$/,
  ],
  [
    "Build and release",
    /^scripts\/|^\.cargo\/|(^|\/)build\.rs$|(^|\/)vite\.config\.\w+$|^src-tauri\/installer\/|(^|\/)\.git(attributes|ignore|modules)$|\.(exe|com|cmd|bat|ps1|dll|node)$/i,
  ],
  ["How it updates itself", /^(src-tauri|crates\/core)\/src\/updates(\.rs$|\/)/],
  [
    "What the program may do",
    /^src-tauri\/(capabilities|permissions)\/|(^|\/)tauri[\w.]*\.conf\.json5?$|^clippy\.toml$/,
  ],
];

/** `numstat`: of `git diff --numstat -z --no-renames`. */
export function sortChanges(numstat) {
  const files = numstat
    .split("\0")
    .filter(Boolean)
    .map((entry) => {
      const [added, removed, ...path] = entry.split("\t");
      return { added, removed, path: path.join("\t") };
    });
  const groups = FIRST.map(([title]) => ({ title, files: [] }));
  const rest = [];
  for (const file of files) {
    const index = FIRST.findIndex(([, pattern]) => pattern.test(file.path));
    (index === -1 ? rest : groups[index].files).push(file);
  }
  return { groups: groups.filter((group) => group.files.length), rest };
}

export function describeChanges(numstat) {
  const { groups, rest } = sortChanges(numstat);
  const lines = [];
  for (const { title, files } of groups) {
    lines.push(`      ${title}`);
    for (const { added, removed, path } of files) {
      const size = added === "-" ? "not text" : `+${added} -${removed}`;
      lines.push(`        ${size.padEnd(12)} ${plainly(path)}`);
    }
  }
  if (!groups.length) lines.push("      Nothing in the build, the dependencies or the permissions");
  const folders = new Map();
  for (const file of rest) folders.set(folderOf(file), (folders.get(folderOf(file)) ?? 0) + 1);
  const others = [...folders].map(([folder, count]) => `${plainly(folder)} ${count}`);
  if (others.length) lines.push(`      Other files: ${others.join(", ")}`);
  return lines;
}

function folderOf({ path }) {
  return path.includes("/") ? path.slice(0, path.indexOf("/")) : "root";
}

/** On one line, and no letter that only looks like another. */
function plainly(path) {
  return printable(path).replace(/[^\x20-\x7e]/g, "?");
}
