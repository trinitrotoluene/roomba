// `pnpm shots:app [seconds] [key…]`: runs the whole app against the fake API without a screen or the game, and saves
// what it shows after that many seconds to shots/app.png: signed in, the overlay, and settings opened by a second launch.
// With keys instead (`F7 "text:exq rope" Down Return`) each is pressed, a second apart, before the picture.
// The screens are those of RUMTERM_SCREENS (a folder) or RUMTERM_SCREENS_URL. Without either there are none: this never asks the site.
// Optional, Linux only. Needs xvfb, dbus and imagemagick from apt, and xdotool.
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { cargoTarget, root, run } from "./lib.mjs";

const [seconds = "6", ...keys] = process.argv.slice(2);
// They become words of a shell script.
const usable = keys.every((key) => /^(\w+|text:[\w ]+)$/.test(key));
if (!/^\d+$/.test(seconds) || !usable) {
  console.error('Usage: pnpm shots:app [seconds] [F7 "text:some words" Return …]');
  process.exit(2);
}
if ((await run("command -v xdotool")).code !== 0) {
  console.error("Signing in needs xdotool: sudo apt install xdotool");
  process.exit(1);
}
if (!process.env.RUMTERM_SCREENS) process.env.RUMTERM_SCREENS_URL ??= "http://localhost:9";
const PORT = 8788;
const app = join(cargoTarget, "debug", "rumterm-overlay");
const out = join(root, "shots", "app.png");

async function must(command) {
  const { code, output } = await run(command);
  if (code !== 0) {
    console.error(`$ ${command}\n${output.trim()}`);
    process.exit(code);
  }
  return output;
}

const press = (key) =>
  key.startsWith("text:") ? `xdotool type "${key.slice(5)}"` : `xdotool key ${key}`;

// With the bundled pages, so that the content security policy applies as in a release.
await must("tauri build --debug --no-bundle");
await mkdir(join(root, "shots"), { recursive: true });
const session = [
  // A folder of its own, so that nothing of an earlier run is there.
  "export HOME=$(mktemp -d); unset XDG_CONFIG_HOME XDG_DATA_HOME",
  `node scripts/fake-api.mjs ${PORT} & api=$!`,
  // The program opens the page of the sign-in with this. The player approves it at once.
  `mkdir $HOME/bin; printf "#!/bin/sh\\nexec node ${join(root, "scripts/fake-api/approve.mjs")} \\"\\$1\\"\\n" > $HOME/bin/xdg-open`,
  "chmod +x $HOME/bin/xdg-open; export PATH=$HOME/bin:$PATH",
  "sleep 1",
  `RUMTERM_API_URL=http://localhost:${PORT} "${app}" --always-show & first=$!`,
  // Settings opens by itself, on the page with the button to sign in.
  "sleep 4; xdotool key Tab; xdotool key Return; sleep 2",
  // A second launch brings settings before the overlay.
  keys.length > 0 ? `sleep ${seconds}` : `"${app}"; sleep ${seconds}`,
  ...keys.map((key) => `${press(key)}; sleep 1`),
  `import -window root "${out}"; code=$?`,
  "kill $first $api; rm -r $HOME; exit $code",
].join("\n");
const log = await must(
  `xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- sh -c '${session}'`,
);
console.log(
  log
    .split("\n")
    .filter((line) => /^\d{4}-/.test(line))
    .join("\n"),
);
console.log("shots/app.png");
