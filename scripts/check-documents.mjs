// Compares contract/documents and contract/reads with the list the site publishes: the server may refuse a document that isn't
// on it, byte for byte. `--from <file>` reads that list from a file instead of the network.
import { readFile } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { fail, filesBelow, root } from "./lib.mjs";

const PUBLISHED = "https://rumbagh.app/trusted-documents.json";

const from = process.argv.indexOf("--from");
const file = from === -1 ? null : process.argv[from + 1];
if (from !== -1 && !file) throw new Error("--from needs a file.");

const { documents } = JSON.parse(file ? await readFile(resolve(file), "utf8") : await download());
if (!Array.isArray(documents) || documents.length === 0) throw new Error("The list is empty.");
const published = new Map(documents.map(({ name, body }) => [name, body]));

const ours = [...(await filesBelow("contract/documents")), ...(await filesBelow("contract/reads"))];
for (const path of ours) {
  const name = basename(path, ".graphql");
  const body = published.get(name);
  if (body === undefined) fail(`${name}: no longer published.`);
  else if (body !== (await readFile(join(root, path), "utf8")))
    fail(`${name}: differs from the site's.`);
}
if (!process.exitCode) console.log(`${ours.length} documents match.`);

async function download() {
  const answer = await fetch(PUBLISHED, { signal: AbortSignal.timeout(30_000) });
  if (!answer.ok) throw new Error(`${PUBLISHED} answered ${answer.status}.`);
  return answer.text();
}
