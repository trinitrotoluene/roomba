// `pnpm build:windows`: a Windows release build in dist-windows/: the installer and its checksum. release.yml runs it on
// Windows (MSVC); on Linux it cross-builds one to try out (GNU), which needs mingw-w64 and nsis.
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { cargoTarget, root, run } from "./lib.mjs";
import { notices } from "./notices.mjs";

const native = process.platform === "win32";
const target = `x86_64-pc-windows-${native ? "msvc" : "gnu"}`;
const built = join(cargoTarget, target, "release");
const installers = join(built, "bundle", "nsis");
const NOTICES = "Third-party notices.txt";
const out = join(root, "dist-windows");

async function must(command) {
  const { code } = await run(command, { inherit: true });
  if (code !== 0) process.exit(code);
}

// A trial build has the screens of this folder in it and never asks the site (src-tauri/build.rs). About says so.
const trial = process.env.RUMTERM_TRIAL_SCREENS;
if (trial) {
  process.env.RUMTERM_TRIAL_SCREENS = resolve(root, trial);
  console.log(`A TRIAL BUILD, not to hand out as a release: its screens are those of ${trial}.`);
}

await rm(installers, { recursive: true, force: true });
// The notices are made here, so only here does the installer know of them: in tauri.conf.json every other build would
// miss the file.
const made = join(cargoTarget, "notices");
await mkdir(made, { recursive: true });
await writeFile(join(made, NOTICES), notices(target));
const config = join(made, "tauri.json");
const resources = { [join(made, NOTICES)]: NOTICES };
await writeFile(config, JSON.stringify({ bundle: { resources } }));
await must(`tauri build --ci --target ${target} --bundles nsis --config "${config}" -- --locked`);
await must(
  `node scripts/check-release.mjs "${join(built, "rumterm-overlay.exe")}" ${native ? "msvc" : "gnu"}`,
);
// The ways to give a debug build other screens. A release must not know of them.
const program = await readFile(join(built, "rumterm-overlay.exe"), "latin1");
for (const name of ["RUMTERM_SCREENS", "RUMTERM_SCREENS_URL"]) {
  if (!program.includes(name)) continue;
  console.error(`The release program knows of ${name}.`);
  process.exit(1);
}

await mkdir(out, { recursive: true });
// Only the last build's files: a folder there is somebody's copy to keep.
const old = (await readdir(out, { withFileTypes: true })).filter((entry) => entry.isFile());
await Promise.all(old.map((entry) => rm(join(out, entry.name))));
const [installer] = (await readdir(installers)).filter((name) => name.endsWith("-setup.exe"));
// Without spaces, which GitHub would replace in a release's file names.
const setup = installer.replace(
  "RumTerm Overlay",
  trial ? "rumterm-overlay-trial" : "rumterm-overlay",
);
await copyFile(join(installers, installer), join(out, setup));

const hash = createHash("sha256").update(await readFile(join(out, setup)));
const sum = `${hash.digest("hex")}  ${setup}\n`;
await writeFile(join(out, "SHA256SUMS"), sum);
console.log(`\nIn ${out}:\n${sum}`);
