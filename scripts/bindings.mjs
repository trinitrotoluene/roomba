// `pnpm bindings`: writes the TypeScript types of crates/core/src/view to ui/src/bindings.
// `--check`: runs all Rust tests, which write the types elsewhere, and fails if the committed ones differ.
import { mkdir, readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { fail, filesBelow, root, run } from "./lib.mjs";

const COMMITTED = "ui/src/bindings";
const FRESH = "target/bindings";

const check = process.argv.includes("--check");
const folder = check ? FRESH : COMMITTED;

// Emptied first, so that the file of a type that is gone goes too.
await rm(join(root, folder), { recursive: true, force: true });
await mkdir(join(root, folder), { recursive: true });

const { code, output } = await run(
  check
    ? "cargo test --workspace --locked --quiet"
    : "cargo test -p rumterm-core --quiet export_bindings",
  { env: { TS_RS_EXPORT_DIR: join(root, folder) } },
);
if (code !== 0) {
  fail(output.trim());
} else if (check) {
  const stale = await differences();
  if (stale.length > 0) {
    fail(`Out of date in ${COMMITTED}: ${stale.join(", ")}. Run "pnpm bindings".`);
  }
}

async function differences() {
  const names = (paths, base) => paths.map((path) => path.slice(base.length + 1));
  const all = new Set([
    ...names(await filesBelow(COMMITTED), COMMITTED),
    ...names(await filesBelow(FRESH), FRESH),
  ]);
  const read = (base, name) => readFile(join(root, base, name), "utf8").catch(() => null);
  const stale = [];
  for (const name of all) {
    if ((await read(COMMITTED, name)) !== (await read(FRESH, name))) stale.push(name);
  }
  return stale;
}
