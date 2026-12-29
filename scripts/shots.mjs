// `pnpm shots [text]`: saves a picture of each gallery state (whose name contains the text) to shots/.
// Optional, for a look without a screen. Needs Playwright and its Chromium installed on the machine: this
// project doesn't depend on them.
import { mkdir, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import { createServer } from "vite";
import { root } from "./lib.mjs";

const wanted = process.argv[2] ?? "";
const out = join(root, "shots");

let chromium;
try {
  // `require`, unlike `import`, also finds a global install through NODE_PATH.
  ({ chromium } = createRequire(import.meta.url)("playwright"));
} catch {
  console.error("Playwright isn't installed: npm install --global playwright, then set NODE_PATH.");
  process.exit(1);
}

const server = await createServer({
  configFile: join(root, "ui", "vite.config.ts"),
  server: { port: 1421 },
  logLevel: "error",
});
await server.listen();
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  page.on("pageerror", (error) => {
    console.error(error);
    process.exitCode = 1;
  });
  await page.goto("http://localhost:1421/gallery.html", { waitUntil: "networkidle" });
  await page.locator("[data-shot]").first().waitFor();
  await rm(out, { recursive: true, force: true });
  await mkdir(out);
  for (const shot of await page.locator("[data-shot]").all()) {
    const name = await shot.getAttribute("data-shot");
    if (!name.includes(wanted)) continue;
    await shot.screenshot({ path: join(out, `${name}.png`) });
    console.log(`shots/${name}.png`);
  }
} finally {
  await browser.close();
  await server.close();
}
