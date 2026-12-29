import assert from "node:assert/strict";
import { test } from "node:test";
import type { OptionsView } from "../bindings/OptionsView";
import { kept, type Chosen } from "./chosen.ts";

void test("a choice is shown until the app has it, and never comes back", () => {
  const options = {} as OptionsView;
  let chosen: Chosen | undefined = { options, saving: 1, over: "on" };
  // The view with it may come before the word that it was saved, or after.
  assert.ok(kept(chosen, "off"));
  chosen = kept({ ...chosen, saving: 0 }, "on");
  assert.ok(chosen);
  chosen = kept(chosen, "off");
  // Turned on again over the game.
  assert.equal(kept(chosen, "on"), undefined);
});
