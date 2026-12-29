#!/usr/bin/env node
// Stands in for ssh-keygen in the tests, so that git signs tags without a key. The "signature" is whose key it would be,
// and the text's hash.
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const args = process.argv.slice(2);
const option = (name) => args[args.indexOf(name) + 1];
const hash = (text) => createHash("sha256").update(text).digest("hex");
const HEAD = "-----BEGIN SSH SIGNATURE-----";
const END = "-----END SSH SIGNATURE-----";

if (option("-Y") === "sign") {
  const file = args.at(-1);
  const key = readFileSync(option("-f"), "utf8").trim().split(" ")[1];
  writeFileSync(`${file}.sig`, `${HEAD}\n${key} ${hash(readFileSync(file))}\n${END}\n`);
} else {
  const [key, of] = readFileSync(option("-s"), "utf8").split("\n")[1].split(" ");
  const allowed = readFileSync(option("-f"), "utf8").includes(` ${key}`);
  if (!allowed) process.exit(1);
  if (option("-Y") === "find-principals") console.log("owner");
  else if (hash(readFileSync(0)) !== of) process.exit(1);
  else console.log('Good "git" signature for owner with ED25519 key SHA256:none');
}
