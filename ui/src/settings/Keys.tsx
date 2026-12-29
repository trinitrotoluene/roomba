import type { HotkeyName } from "../bindings/HotkeyName";
import type { HotkeysView } from "../bindings/HotkeysView";
import type { HotkeyView } from "../bindings/HotkeyView";
import { saveKey } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { Problem, Row } from "./Row";
import styles from "./Settings.module.css";
import { useKeyPress } from "./useKeyPress";

export function Keys({ hotkeys }: { hotkeys: HotkeysView }) {
  return (
    <>
      <Key name="lookup" label="Search" hotkey={hotkeys.lookup} />
      <Key name="interact" label="Use the overlay" hotkey={hotkeys.interact} />
      <Key name="hide" label="Show or hide the overlay" hotkey={hotkeys.hide} />
    </>
  );
}

function Key({ name, label, hotkey }: { name: HotkeyName; label: string; hotkey: HotkeyView }) {
  const [run, error] = useCommand();
  const [isListening, listen] = useKeyPress(run, (keys) => run(() => saveKey(name, keys)));
  return (
    <>
      <Row label={label}>
        <button
          type="button"
          className={styles.button}
          aria-label={`${label}: ${isListening ? "Press a key" : hotkey.keys}`}
          onClick={listen}
        >
          {isListening ? "Press a key" : hotkey.keys}
        </button>
      </Row>
      {!isListening && <Problem text={error ?? troubleOf(hotkey)} />}
    </>
  );
}

/** What is wrong with the one there is. */
function troubleOf({ keys, state, unusable }: HotkeyView): string | null {
  if (state === "taken") return `${keys} is taken by another program.`;
  return unusable === null ? null : `"${unusable}" isn't a key, so this one is used.`;
}
