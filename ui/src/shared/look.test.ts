import assert from "node:assert/strict";
import { test } from "node:test";
import { followLook, resolve } from "./look.ts";

void test("the look that follows Windows is one the screens know, and the others stay as saved", () => {
  // The second is of a later version.
  for (const theme of ["system", "later"]) {
    assert.deepEqual(resolve({ theme, clear: 30 }, true), { theme: "dusk", clear: 30 });
    assert.deepEqual(resolve({ theme, clear: 30 }, false), { theme: "dawn", clear: 30 });
    // More than dawn allows: the same in both.
    assert.deepEqual(resolve({ theme, clear: 90 }, true), { theme: "dusk", clear: 4 });
    assert.deepEqual(resolve({ theme, clear: 90 }, false), { theme: "dawn", clear: 4 });
  }
  const chosen = { theme: "rumterm", clear: 90 };
  assert.deepEqual(resolve(chosen, false), chosen);
});

void test("a screen hears of Windows' change, also of one that nobody told of, and of nothing twice", () => {
  const windows = Object.assign(new EventTarget(), { matches: true });
  const look = followLook(windows);
  const heard: string[] = [];
  look.watch(({ theme, clear }) => {
    heard.push(`${theme} ${clear}`);
  });
  const turn = (isDark: boolean, isTold = true) => {
    windows.matches = isDark;
    if (isTold) windows.dispatchEvent(new Event("change"));
  };
  turn(false);

  const automatic = { theme: "system", clear: 4 };
  look.set(automatic);
  look.set(automatic);
  turn(true);
  // Hidden meanwhile: the next view brings it.
  turn(false, false);
  look.set(automatic);
  look.set({ theme: "contrast", clear: 0 });
  turn(true);
  assert.deepEqual(heard, ["dawn 4", "dusk 4", "dawn 4", "contrast 0"]);
});
