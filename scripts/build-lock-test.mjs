// `pnpm build:lock-test`: the lock test (src-tauri/src/lock_test.rs) for Windows, in dist-windows/lock-test/, as a program and
// a zip to hand over. It is built as a release is: MSVC on Windows, GNU on Linux.
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { root, run, cargoTarget } from "./lib.mjs";

const native = process.platform === "win32";
const linker = native ? "msvc" : "gnu";
const target = `x86_64-pc-windows-${linker}`;
const built = join(cargoTarget, target, "release");
const out = join(root, "dist-windows", "lock-test");
const NAME = "rumterm-lock-test";

async function must(command) {
  const { code } = await run(command, { inherit: true });
  if (code !== 0) process.exit(code);
}

await must(`tauri build --ci --target ${target} --no-bundle --features lock-test -- --locked`);
const program = join(built, "rumterm-overlay.exe");
await must(`node scripts/check-release.mjs "${program}" ${linker} lock-test`);

await rm(out, { recursive: true, force: true });
await mkdir(out, { recursive: true });
await copyFile(program, join(out, `${NAME}.exe`));
// Nobody should find it where the real program is expected.
await rm(program);
const files = [`${NAME}.exe`];
if (!native) {
  // A GNU build doesn't start without the DLL beside it.
  await copyFile(join(built, "WebView2Loader.dll"), join(out, "WebView2Loader.dll"));
  files.push("WebView2Loader.dll");
}
for (const [font, name] of [
  ["roboto-mono", "Roboto Mono"],
  ["onest", "Onest"],
  ["josefin-sans", "Josefin Sans"],
]) {
  const license = `${name} license.txt`;
  await copyFile(
    join(root, "node_modules/@fontsource-variable", font, "LICENSE"),
    join(out, license),
  );
  files.push(license);
}

const names = files.map((name) => `"${name}"`).join(" ");
// By its full path, as in build-windows.mjs.
const zip = native ? "%SystemRoot%\\System32\\tar.exe -a -c -f" : "zip -q";
await must(`cd "${out}" && ${zip} "${NAME}.zip" ${names}`);
const hash = createHash("sha256").update(await readFile(join(out, `${NAME}.zip`)));
const sum = `${hash.digest("hex")}  ${NAME}.zip\n`;
await writeFile(join(out, "SHA256SUMS"), sum);
console.log(`\nIn ${out}:\n${sum}`);
