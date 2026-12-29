// `node scripts/art.mjs`: makes the program's icons and the installer's pictures from the SVGs beside them. Their results
// are committed, so only who changes a drawing runs it. Needs Playwright, as shots.mjs does.
import { readFile, writeFile } from "node:fs/promises";
// In the page:
/* global document, createImageBitmap, OffscreenCanvas */
import { createRequire } from "node:module";
import { join } from "node:path";
import { root } from "./lib.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");
const icons = join(root, "src-tauri/icons");
const installer = join(root, "src-tauri/installer");
const fonts = join(root, "node_modules/@fontsource-variable/roboto-mono/files");
const font = await readFile(join(fonts, "roboto-mono-latin-wght-normal.woff2"), "base64");

/** The drawing for a size. The logo's eyes and outline blur in small ones. */
const drawing = (size) => (size <= 16 ? "icon-16.svg" : size <= 32 ? "icon-small.svg" : "icon.svg");

const browser = await chromium.launch();
const page = await browser.newPage();

async function png(file, width, height) {
  const svg = await readFile(file, "utf8");
  await page.setViewportSize({ width, height });
  await page.setContent(`<style>
    @font-face { font-family: "Roboto Mono"; font-weight: 100 700; src: url("data:font/woff2;base64,${font}") }
    body { margin: 0 } svg { display: block; width: ${width}px; height: ${height}px }
  </style>${svg}`);
  await page.evaluate(() => document.fonts.ready);
  return page.screenshot({ omitBackground: true });
}

/** Rows from the bottom up, blue first, as both of Windows' formats want them. */
async function pixels(image, bytes) {
  const { width, height, rgba } = await page.evaluate(async (base64) => {
    const answer = await fetch(`data:image/png;base64,${base64}`);
    const bitmap = await createImageBitmap(await answer.blob(), { premultiplyAlpha: "none" });
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
    context.drawImage(bitmap, 0, 0);
    const { width, height, data } = context.getImageData(0, 0, bitmap.width, bitmap.height);
    return { width, height, rgba: [...data] };
  }, image.toString("base64"));
  const stride = Math.ceil((width * bytes) / 4) * 4;
  const out = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const from = (y * width + x) * 4;
      const [red, green, blue, alpha] = rgba.slice(from, from + 4);
      out.set([blue, green, red, alpha].slice(0, bytes), (height - 1 - y) * stride + x * bytes);
    }
  }
  return out;
}

function header(width, height, bits, size) {
  const out = Buffer.alloc(40);
  out.writeUInt32LE(40, 0);
  out.writeInt32LE(width, 4);
  out.writeInt32LE(height, 8);
  out.writeUInt16LE(1, 12);
  out.writeUInt16LE(bits, 14);
  out.writeUInt32LE(size, 20);
  return out;
}

/** An icon's image: 256 px as a PNG, the smaller ones as bitmaps, which every tool reads. */
async function entry(size) {
  const image = await png(join(icons, drawing(size)), size, size);
  if (size === 256) return { size, data: image };
  const colours = await pixels(image, 4);
  // The mask counts for nothing beside an alpha channel, but has to be there.
  const mask = Buffer.alloc(Math.ceil(size / 32) * 4 * size);
  return { size, data: Buffer.concat([header(size, size * 2, 32, 0), colours, mask]) };
}

/** What NSIS takes: 24 bits, not compressed. */
async function bmp(name, width, height) {
  const colours = await pixels(await png(join(installer, `${name}.svg`), width, height), 3);
  const start = Buffer.alloc(14);
  start.write("BM");
  start.writeUInt32LE(54 + colours.length, 2);
  start.writeUInt32LE(54, 10);
  const all = Buffer.concat([start, header(width, height, 24, colours.length), colours]);
  await writeFile(join(installer, `${name}.bmp`), all);
}

// The tray and title bars take 16 to 32, the taskbar 24 to 48, at 100% to 200%.
const entries = [];
for (const size of [16, 20, 24, 28, 32, 40, 48, 64, 256]) entries.push(await entry(size));
const index = Buffer.alloc(6 + 16 * entries.length);
index.writeUInt16LE(1, 2);
index.writeUInt16LE(entries.length, 4);
let at = index.length;
entries.forEach(({ size, data }, number) => {
  const line = 6 + 16 * number;
  index.writeUInt8(size % 256, line);
  index.writeUInt8(size % 256, line + 1);
  index.writeUInt16LE(1, line + 4);
  index.writeUInt16LE(32, line + 6);
  index.writeUInt32LE(data.length, line + 8);
  index.writeUInt32LE(at, line + 12);
  at += data.length;
});
await writeFile(
  join(icons, "icon.ico"),
  Buffer.concat([index, ...entries.map(({ data }) => data)]),
);
// For other systems, in development.
await writeFile(join(icons, "32x32.png"), await png(join(icons, drawing(32)), 32, 32));
await writeFile(join(icons, "128x128.png"), await png(join(icons, drawing(128)), 128, 128));
await writeFile(join(icons, "128x128@2x.png"), await png(join(icons, drawing(256)), 256, 256));

// Windows stretches these two when the screen is scaled: keep thin lines out of them.
await bmp("sidebar", 164, 314);
await bmp("header", 150, 57);
await browser.close();
