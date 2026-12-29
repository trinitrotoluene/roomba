// What is saved, as the screens hear of it: one look follows Windows, and is dusk or dawn by the time a screen is told.
import type { Look } from "../bindings/Look";
import { themes, type Theme } from "./themes.ts";

export type Shown = Pick<Look, "theme" | "clear">;
type OnLook = (look: Shown) => void;
/** Whether Windows is dark: what `prefersDark` gives, or a test's own. */
export type Dark = Pick<MediaQueryList, "matches" | "addEventListener" | "removeEventListener">;

const find = (id: string) => themes.find((theme) => theme.id === id);
const dusk = find("dusk") ?? themes[0];
const dawn = find("dawn") ?? themes[0];

/** What the player has before choosing (core/look.rs). Not in themes.json, which says what the screens know. */
export const AUTOMATIC = {
  id: "system",
  name: "Automatic (Dawn/Dusk)",
  dusk,
  dawn,
  clear: dusk.clear,
  /** What both allow, so that the one number stands when Windows changes. */
  most: Math.min(dusk.most, dawn.most),
} satisfies Pick<Theme, "id" | "name" | "clear" | "most"> & Record<"dusk" | "dawn", Theme>;

/** What was chosen, or what stands in for one that this version doesn't know. */
export const chosenOf = (id: string) => find(id) ?? AUTOMATIC;

/** The web view has it from Windows' mode for programs. */
export const prefersDark = (): Dark => matchMedia("(prefers-color-scheme: dark)");

/** One that the screens know. */
export function resolve({ theme, clear }: Shown, isDark: boolean): Shown {
  if (chosenOf(theme) !== AUTOMATIC) return { theme, clear };
  return {
    theme: (isDark ? dusk : dawn).id,
    clear: clear <= AUTOMATIC.most ? clear : AUTOMATIC.clear,
  };
}

/** For a screen's host: tells the look at once, and when it or Windows becomes another. */
export function followLook(dark = prefersDark()) {
  const watchers = new Set<OnLook>();
  let saved: Shown | null = null;
  let last: Shown | null = null;

  const update = () => {
    if (!saved) return;
    const now = resolve(saved, dark.matches);
    if (last?.theme === now.theme && last.clear === now.clear) return;
    last = now;
    for (const onLook of watchers) onLook({ ...now });
  };
  dark.addEventListener("change", update);

  return {
    /** With every view: a hidden page may hear of Windows' change only once it is seen. */
    set(look: Shown) {
      saved = look;
      update();
    },
    watch(onLook: OnLook) {
      // Its own, as the same function may be given twice.
      const tell: OnLook = (look) => onLook(look);
      watchers.add(tell);
      if (last) tell({ ...last });
      return () => void watchers.delete(tell);
    },
    /** Nobody who watches so far does any more. */
    clear: () => watchers.clear(),
  };
}
