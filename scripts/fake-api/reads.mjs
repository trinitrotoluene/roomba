// What a screen's queries are answered with: the files of reads/, read each time.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { root } from "../lib.mjs";

export async function answer(name, variables) {
  const file = join(root, "scripts/fake-api/reads", `${name}.json`);
  const data = JSON.parse(await readFile(file, "utf8"));
  return Object.fromEntries(
    Object.entries(data).map(([field, value]) => [field, fits(value, variables)]),
  );
}

/** A list stands for the rows whose text has the one searched for, or for the one row with the id asked for: its
 *  `rows`, where that answer is a list itself. */
function fits(value, variables) {
  if (!Array.isArray(value)) return value;
  const text = variables?.search?.toLowerCase();
  if (text !== undefined) {
    return value.filter(({ name, username }) => (name ?? username).toLowerCase().includes(text));
  }
  // Whose a row is, where one account's are asked for.
  if (value.some((row) => row.accountEntityId !== undefined)) {
    const account = variables?.accountEntityId ?? null;
    return value.filter((row) => row.accountEntityId === account);
  }
  const id = ["entityId", "playerId", "claimId", "slug"].find(
    (key) => variables?.[key] !== undefined,
  );
  if (!id) return value;
  const row = value.find((row) => row[id] === variables[id]);
  return row?.rows ?? row ?? null;
}
