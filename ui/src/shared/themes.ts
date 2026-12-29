// The themes, for settings: its window looks like the overlay. They are part of the program, not of the screens it fetches.
import type { CSSProperties } from "react";
import listed from "../../../contract/interface/themes.json" with { type: "json" };
import type { Look } from "../bindings/Look";

export interface Theme {
  id: string;
  name: string;
  isLight: boolean;
  /** How see-through its panels are, in percent: as it comes, and at most. */
  clear: number;
  most: number;
  radius: number;
  /** Its text isn't in Roboto Mono. */
  isPlain: boolean;
  /** By the names in tokens.css, without the dashes. What is missing is as there. */
  colours: Record<string, string>;
}

/** What the screens know. The one that follows Windows is in look.ts. */
export const themes = listed as unknown as [Theme, ...Theme[]];

/** As the screens take what is saved: a theme they don't know is the first, and more to see through than it allows is as it comes. */
export function themeOf({ theme: id, clear }: Pick<Look, "theme" | "clear">) {
  const theme = themes.find((one) => one.id === id);
  if (!theme) return { theme: themes[0], clear: themes[0].clear };
  return { theme, clear: clear <= theme.most ? clear : theme.clear };
}

/** For an element, all of which then has the theme's values. */
export function dressOf({ colours, clear, radius, isLight, isPlain }: Theme) {
  const { panel, ...others } = colours;
  const named = Object.entries(others).map(([name, colour]) => [`--${name}`, colour]);
  return {
    style: {
      ...Object.fromEntries(named),
      ...(panel && { "--panel-solid": panel }),
      "--solid": `${100 - clear}%`,
      "--radius": `${radius}px`,
      "--hover": isLight ? "rgb(0 0 0 / 5%)" : "rgb(255 255 255 / 4%)",
      // A light theme's track is dark, for the colours of a bar.
      "--off": isLight ? "var(--row)" : "var(--track)",
      "--scheme": isLight ? "light" : "dark",
      "--font": isPlain ? '"Onest", "Segoe UI", sans-serif' : '"Roboto Mono", Consolas, monospace',
    } as CSSProperties,
    // It has a head of its own colours, cut corners, and headings in capitals.
    ...(colours.head && { "data-dressed": "" }),
  };
}
