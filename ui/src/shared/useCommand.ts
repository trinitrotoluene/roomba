import { useState } from "react";
import { toUiError } from "../ipc";

/** Runs commands, and holds why the last one failed for the page to show. */
export function useCommand(): [
  run: (command: () => Promise<unknown>) => void,
  error: string | null,
] {
  const [error, setError] = useState<string | null>(null);
  const run = (command: () => Promise<unknown>) => {
    command().then(
      () => setError(null),
      (reason: unknown) => setError(toUiError(reason).message),
    );
  };
  return [run, error];
}
