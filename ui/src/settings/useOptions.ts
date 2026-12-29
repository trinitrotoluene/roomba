import { useState } from "react";
import type { OptionsView } from "../bindings/OptionsView";
import { saveSettings, toUiError } from "../ipc";
import { kept, type Chosen } from "./chosen";

export type SaveOption = <K extends keyof OptionsView>(option: K, value: OptionsView[K]) => void;

export interface UsedOptions {
  shown: OptionsView;
  save: SaveOption;
  isSaving: boolean;
  /** Why the last change wasn't saved, if it was one of these. */
  problem: (...options: (keyof OptionsView)[]) => string | null;
}

/**
 * The options, each change of which is saved at once. Shown is what was chosen last, until the app says something else:
 * all are sent together, and the player may have moved the overlay since. So call this once for the window.
 */
export function useOptions(options: OptionsView): UsedOptions {
  const [last, setChosen] = useState<Chosen>();
  const [error, setError] = useState<{ option: keyof OptionsView; message: string } | null>(null);
  const said = JSON.stringify(options);
  const chosen = kept(last, said);
  if (chosen !== last) setChosen(chosen);
  const shown = chosen?.options ?? options;
  const save: SaveOption = (option, value) => {
    const next = { ...shown, [option]: value };
    setChosen((last) => ({ options: next, saving: (last?.saving ?? 0) + 1, over: said }));
    const saved = () => setChosen((last) => last && { ...last, saving: last.saving - 1 });
    saveSettings(next).then(
      () => {
        saved();
        setError(null);
      },
      (reason: unknown) => {
        // A later choice may have been made meanwhile.
        setChosen((last) => (last?.options === next ? undefined : last));
        saved();
        setError({ option, message: toUiError(reason).message });
      },
    );
  };
  const problem = (...asked: (keyof OptionsView)[]) =>
    error && asked.includes(error.option) ? error.message : null;
  return { shown, save, isSaving: (chosen?.saving ?? 0) > 0, problem };
}
