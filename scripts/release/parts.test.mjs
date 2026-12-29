import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { describeChanges } from "./changes.mjs";
import { versionIn } from "./signature.mjs";
import { printable, programAt, withoutSecrets } from "./tools.mjs";

test("where an attack on the build would hide comes first", () => {
  const paths = [
    "ui/src/page.ts",
    "ui/src/a\u001b[2J.ts",
    "src-tauri/capabilities/overlay.json",
    "src-tauri/src/updates.rs",
    "crates/core/build.rs",
    "crates/core/Cargo.toml",
    ".github/workflows/release.yml",
    "src-tauri/update-key.pub",
  ];
  const lines = describeChanges(paths.map((path) => `1\t2\t${path}\0`).join(""));
  const order = lines.filter((line) => /^ {6}\S/.test(line)).map((line) => line.trim());
  assert.deepEqual(order, [
    "The key players trust",
    "GitHub's workflows",
    "Dependencies",
    "Build and release",
    "How it updates itself",
    "What the program may do",
    "Other files: ui 2",
  ]);
  const hostile = describeChanges("1\t2\tscripts/a\u001b[2J.mjs\0").join("\n");
  assert.ok(!hostile.includes("\u001b"));
  const many = Array.from({ length: 30 }, (_, index) => `1\t2\tscripts/${index}.mjs\0`).join("");
  assert.match(describeChanges(many).join("\n"), /scripts\/29\.mjs/);
});

test("what others wrote can't hide a line", () => {
  assert.equal(printable("a\u001b[1A\rb\u202ec\r\nd…"), "a?[1A?b?c\nd…");
});

test("no program is taken from the repository", async (t) => {
  const base = await mkdtemp(join(tmpdir(), "rumterm-program-test-"));
  t.after(() => rm(base, { recursive: true, force: true }));
  const root = join(base, "here");
  const [theirs, real] = [join(root, "node_modules/.bin"), join(base, "bin")];
  const file = process.platform === "win32" ? "gh.exe" : "gh";
  for (const folder of [theirs, real]) {
    await mkdir(folder, { recursive: true });
    await writeFile(join(folder, file), "");
  }
  const env = { Path: [".", "", root, theirs, real].join(delimiter) };
  assert.equal(programAt("gh", env, root), join(real, file));
  assert.throws(() => programAt("gh", { Path: theirs }, root), /isn't installed/);
});

test("an installer's own version is read", () => {
  const field = (text) => Buffer.from(text, "utf16le");
  const file = Buffer.concat([Buffer.from("MZ."), field("FileVersion\0\0" + "1.10.0\0\0&")]);
  assert.equal(versionIn(file), "1.10.0");
  assert.equal(versionIn(Buffer.from("MZ")), "");
});

test("a key in the environment is passed to nobody", () => {
  const env = { PATH: "/bin", TAURI_SIGNING_PRIVATE_KEY: "x", GH_TOKEN: "y" };
  assert.deepEqual(withoutSecrets(env), { PATH: "/bin" });
});
