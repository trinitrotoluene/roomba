import { useEffect, useEffectEvent, useState } from "react";
import { listenForKey } from "../ipc";

/**
 * Waits for the player to press a key, once `listen` is called. Meanwhile the program lets go of its own, which this
 * page would never hear of otherwise. Esc, or going elsewhere, ends it without one.
 */
export function useKeyPress(
  run: (command: () => Promise<unknown>) => void,
  onKeys: (keys: string) => void,
): [isListening: boolean, listen: () => void] {
  /** "heard": the key is still down. Ours again already, it would do at once what it was just chosen for. */
  const [state, setState] = useState<"idle" | "listening" | "heard">("idle");
  const heard = useEffectEvent((event: KeyboardEvent) => {
    // The window's own keys too: Enter that is held since it pressed the button, and those that do something in a page.
    event.preventDefault();
    event.stopPropagation();
    if (state !== "listening" || event.repeat || MODIFIERS.includes(event.key)) return;
    const keys = nameOf(event);
    setState("heard");
    if (keys !== "Escape") onKeys(keys);
  });
  const letGo = useEffectEvent((event: KeyboardEvent) => {
    // Of a key that another program has, we hear only this. Enter may have been down since it pressed the button.
    const isOfOthers =
      state === "listening" && ![...MODIFIERS, "Enter", " ", "Tab", "Escape"].includes(event.key);
    if (isOfOthers) onKeys(nameOf(event));
    if (isOfOthers || state === "heard") setState("idle");
  });
  const isIdle = state === "idle";
  useEffect(() => {
    if (isIdle) return;
    const keyDown = (event: KeyboardEvent) => heard(event);
    const keyUp = (event: KeyboardEvent) => letGo(event);
    const leave = () => setState("idle");
    window.addEventListener("keydown", keyDown, true);
    window.addEventListener("keyup", keyUp, true);
    window.addEventListener("pointerdown", leave, true);
    window.addEventListener("blur", leave);
    return () => {
      window.removeEventListener("keydown", keyDown, true);
      window.removeEventListener("keyup", keyUp, true);
      window.removeEventListener("pointerdown", leave, true);
      window.removeEventListener("blur", leave);
      // It matters only while this window is in front, and ends with it.
      listenForKey(false).catch(() => undefined);
    };
  }, [isIdle]);
  const listen = () =>
    run(async () => {
      await listenForKey(true);
      setState("listening");
    });
  return [state === "listening", listen];
}

const MODIFIERS = ["Control", "Shift", "Alt", "AltGraph", "Meta"];

/** As the program reads it: `Ctrl+Shift+K`, `F9`. */
function nameOf(event: KeyboardEvent): string {
  const { ctrlKey, altKey, shiftKey, metaKey } = event;
  // Windows' own number for the key. Letters and digits must go by it: `code` says where a key is on an American keyboard,
  // and `key` what it types, which may be something else with Ctrl and Alt.
  // eslint-disable-next-line @typescript-eslint/no-deprecated
  const number = event.keyCode;
  const isLetterOrDigit = (number >= 65 && number <= 90) || (number >= 48 && number <= 57);
  // Where there is no letter or digit, but an American keyboard has one, the program would take that: the key goes without a
  // name, which it refuses.
  const isAnotherHere = /^(Key|Digit)/.test(event.code);
  const code = isAnotherHere ? "" : event.code || event.key;
  const key = isLetterOrDigit ? String.fromCharCode(number) : code;
  return [ctrlKey && "Ctrl", altKey && "Alt", shiftKey && "Shift", metaKey && "Super", key]
    .filter(Boolean)
    .join("+");
}
