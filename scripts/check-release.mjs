// `node scripts/check-release.mjs <program.exe> <msvc or gnu> [lock-test]`: what only the finished program can tell.
// `pnpm build:windows` runs it, so a release that fails it can't be made.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { fail, root } from "./lib.mjs";

const [path, linker, test] = process.argv.slice(2);
const program = await readFile(path);

// Debug builds alone may be pointed at another API, at other screens, at a pretend game, or at updates of another key.
for (const name of [
  "RUMTERM_API_URL",
  "RUMTERM_STUB_GAME",
  // And RUMTERM_SCREENS_URL.
  "RUMTERM_SCREENS",
  "RUMTERM_UPDATES_URL",
  "RUMTERM_UPDATES_KEY",
]) {
  if (program.includes(name)) fail(`The program contains ${name}.`);
}

// The one key in it is the maintainer's, or none.
const key = (await readFile(join(root, "src-tauri/update-key.pub"), "utf8")).trim();
const tests = await readFile(join(root, "src-tauri/src/updates/tests.rs"), "utf8");
const testKey = /TEST_KEY: &str\s*=\s*"(.+)"/.exec(tests)?.[1];
if (!testKey || program.includes(testKey)) fail("The program contains the tests' key for updates.");
if (key === "") console.log("It has no key for updates, so it can't update itself.");
// Nothing in the lock test looks for updates, so the compiler leaves the key out.
else if (test === "lock-test") console.log("It never looks for updates.");
else if (program.includes(key)) console.log("It can update itself.");
else fail("The program doesn't contain src-tauri/update-key.pub.");

// The lock test is another program, that must never pass for this one.
if (program.includes("RUMTERM_LOCK_TEST") !== (test === "lock-test")) {
  fail(test ? "This isn't the lock test." : "The program is the lock test.");
}

const SYSTEM_FOLDER = 0x800;
const flags = dependentLoadFlags(program);
if (flags === SYSTEM_FOLDER) {
  console.log("It takes its libraries from Windows' own folder only.");
} else if (linker === "gnu") {
  console.log(
    "Only to try out: a GNU build takes the libraries it starts with from beside it. Releases are MSVC.",
  );
} else {
  fail(`It would take libraries from beside it: its flag is 0x${flags.toString(16)}, not 0x800.`);
}

/** Reads the 64-bit program's "load configuration", where the linker puts /DEPENDENTLOADFLAG. 0: it has none. */
function dependentLoadFlags(file) {
  const header = file.readUInt32LE(0x3c);
  if (file.toString("latin1", header, header + 4) !== "PE\0\0") throw new Error("Not a program.");
  const sections = file.readUInt16LE(header + 6);
  const optional = header + 24;
  if (file.readUInt16LE(optional) !== 0x20b) throw new Error("Not a 64-bit program.");
  const table = optional + file.readUInt16LE(header + 20);
  // Number 10 of the data directories.
  const address = file.readUInt32LE(optional + 112 + 10 * 8);
  if (address === 0) return 0;
  for (let index = 0; index < sections; index += 1) {
    const section = table + index * 40;
    const inside = address - file.readUInt32LE(section + 12);
    if (inside >= 0 && inside < file.readUInt32LE(section + 16)) {
      const config = file.readUInt32LE(section + 20) + inside;
      const size = file.readUInt32LE(config);
      return size >= 80 ? file.readUInt16LE(config + 78) : 0;
    }
  }
  throw new Error("Its load configuration is in no section.");
}
