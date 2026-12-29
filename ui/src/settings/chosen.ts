import type { OptionsView } from "../bindings/OptionsView";

/** What the player chose last here, for as long as the app hasn't said what came of it. */
export interface Chosen {
  options: OptionsView;
  /** How many choices are being saved. */
  saving: number;
  /** What the app said as it was chosen. */
  over: string;
}

/**
 * What is left of it once the app says this. Whoever asks must keep the answer: the app may say again what it said before,
 * as the overlay was changed over the game, and the old choice must not come back with that.
 */
export function kept(chosen: Chosen | undefined, said: string): Chosen | undefined {
  return chosen && (chosen.saving > 0 || chosen.over === said) ? chosen : undefined;
}
