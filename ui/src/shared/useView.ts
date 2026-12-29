import { useEffect, useState } from "react";
import type { UiError } from "../bindings/UiError";
import { watchView, type Views } from "../ipc";

interface ViewState<V> {
  /** Null until the first one arrives. */
  view: V | null;
  error: UiError | null;
}

/** The latest view of the window with this label. */
export function useView<W extends keyof Views>(label: W): ViewState<Views[W]> {
  const [state, setState] = useState<ViewState<Views[W]>>({ view: null, error: null });
  useEffect(
    () =>
      watchView(
        label,
        (view) => {
          setState({ view, error: null });
        },
        (error) => {
          setState((last) => ({ ...last, error }));
        },
      ),
    [label],
  );
  return state;
}
