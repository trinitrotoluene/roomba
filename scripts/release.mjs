// `pnpm release 1.3.0`: the maintainer's one command for a release. GitHub builds it; the key that players' programs trust is on
// the maintainer's own PC, so it is checked and signed there.
// Nothing that changed on GitHub runs here before the maintainer saw it, each run checks everything again, and no script of ours
// reads the key or its password.
//   --check             only says whether all is ready, and changes nothing
//   --important         it closes a security hole: players get a notification
//   --key <file>        where the key is, if not in .rumterm/update.key of your user's folder
//   --old-key-of <tag>  sign with the key of that release, as this one brings another
import { spawnSync } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { root } from "./lib.mjs";
import { release } from "./release/run.mjs";
import { versionIn } from "./release/signature.mjs";
import { Stop, withoutSecrets } from "./release/tools.mjs";

const TAURI = join(root, "node_modules/@tauri-apps/cli/tauri.js");

/** Tauri's own signer asks for the password at the keyboard. This program never sees it, nor reads the key.
 *  Whether it signed: a wrong password is worth another try. */
function sign({ key, installer, version }) {
  const args = [TAURI, "signer", "sign", "-f", key, "--app-version", version, installer];
  const { status, error } = spawnSync(process.execPath, args, {
    cwd: root,
    env: withoutSecrets(process.env),
    // What it says at the end is about another way of releasing. Its question and its errors don't go there.
    stdio: ["inherit", "ignore", "inherit"],
  });
  return !error && status === 0;
}

function readArguments() {
  try {
    const { values, positionals } = parseArgs({
      allowPositionals: true,
      options: {
        check: { type: "boolean", default: false },
        important: { type: "boolean", default: false },
        key: { type: "string" },
        "old-key-of": { type: "string" },
      },
    });
    const version = /^v?(\d+\.\d+\.\d+)$/.exec(positionals[0] ?? "")?.[1];
    if (positionals.length === 1 && version) {
      return {
        version,
        check: values.check,
        important: values.important,
        key: values.key ? resolve(values.key) : join(homedir(), ".rumterm", "update.key"),
        oldKeyOf: values["old-key-of"],
      };
    }
  } catch (error) {
    if (!error.code?.startsWith("ERR_PARSE_ARGS")) throw error;
    console.error(error.message);
  }
  console.error("Say which version, like this: pnpm release 1.3.0");
  return null;
}

const wanted = readArguments();
const folder = wanted && (await mkdtemp(join(tmpdir(), "rumterm-release-")));
try {
  if (!wanted) process.exitCode = 1;
  else {
    const world = {
      root,
      folder,
      gh: ["gh"],
      env: process.env,
      interactive: Boolean(process.stdin.isTTY),
      say: console.log,
      sleep,
      sign,
      versionIn,
    };
    await release(world, wanted);
  }
} catch (error) {
  if (!(error instanceof Stop)) throw error;
  console.error(`\nSTOP. ${error.message}`);
  process.exitCode = 1;
} finally {
  // A virus scanner may still be reading the installer. What stays behind holds no secret.
  const often = { recursive: true, force: true, maxRetries: 10, retryDelay: 200 };
  if (folder) await rm(folder, often).catch(() => console.error(`Left behind: ${folder}`));
}
