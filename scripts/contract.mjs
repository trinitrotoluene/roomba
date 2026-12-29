// `pnpm contract`: writes contract/interface/contract.json, what the site checks its screens against before it serves them:
// the number, the queries this program will send for them and those it sends of its own (by hash), and the themes that settings offers. `--check` only
// compares.
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { fail, filesBelow, root } from "./lib.mjs";

const FILE = join(root, "contract/interface/contract.json");

const text = (path) => readFile(join(root, path), "utf8");
const [, version] =
  /^pub const CONTRACT: u32 = (\d+);$/m.exec(await text("crates/core/src/screens/mod.rs")) ?? [];
const hashesOf = async (folder) => {
  const hashes = {};
  for (const path of (await filesBelow(folder)).sort()) {
    hashes[basename(path, ".graphql")] = createHash("sha256")
      .update(await text(path))
      .digest("hex");
  }
  return hashes;
};
const reads = await hashesOf("contract/reads");
const documents = await hashesOf("contract/documents");
const themes = JSON.parse(await text("contract/interface/themes.json")).map(
  ({ id, clear, most }) => ({ id, clear, most }),
);
const made = `${JSON.stringify({ version: Number(version), reads, documents, themes }, null, 2)}\n`;

if (!process.argv.includes("--check")) await writeFile(FILE, made);
else if ((await readFile(FILE, "utf8")) !== made)
  fail("contract/interface/contract.json is out of date: `pnpm contract`.");
