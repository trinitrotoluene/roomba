import { useSyncExternalStore } from "react";
import { prefersDark } from "../shared/look";

const dark = prefersDark();

function subscribe(onChange: () => void) {
  dark.addEventListener("change", onChange);
  return () => dark.removeEventListener("change", onChange);
}

/** Whether Windows is dark, for the look that follows it. */
export const useDark = () => useSyncExternalStore(subscribe, () => dark.matches);
