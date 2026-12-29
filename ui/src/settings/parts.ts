import type { PartChoice } from "../bindings/PartChoice";

/** A part of the overlay's panel, on or off as it comes. */
export interface KnownPart extends PartChoice {
  name: string;
}

/** Ours, not the screen's: nothing that the site made is shown in settings. One without a name isn't listed. */
const NAMES: Record<string, string> = {
  earnings: "Earnings",
  stamina: "Stamina",
  plan: "Plan",
  items: "Items",
  passive: "Passive crafts",
};

export const named = (told: List): KnownPart[] =>
  told.flatMap(({ id, on }) => {
    const name = Object.hasOwn(NAMES, id) ? NAMES[id] : undefined;
    return name === undefined ? [] : [{ id, on, name }];
  });

/**
 * The parts of the overlay's panel: which are on, in which order. The overlay's own screen reads what is saved by the
 * same rules: what it doesn't know stays where it is, and what the player has never seen comes last, and is off.
 */
type List = readonly PartChoice[];

const has = (list: List, id: string) => list.some((part) => part.id === id);

export function arranged(saved: List | null, known: List): List {
  if (!saved) return known;
  const added = known.filter(({ id }) => !has(saved, id));
  return [...saved, ...added.map(({ id }) => ({ id, on: false }))];
}

export const knownOf = (list: List, known: List): List => list.filter(({ id }) => has(known, id));

/** With one of those that are known at that place among them. The others stay where they are. */
export function moved(list: List, known: List, id: string, to: number): List {
  const shown = knownOf(list, known);
  const part = shown.find((it) => it.id === id);
  if (!part) return list;
  const next = shown.filter((it) => it !== part);
  next.splice(to, 0, part);
  return list.map((it) => (has(known, it.id) ? (next.shift() ?? it) : it));
}

export const turned = (list: List, id: string, on: boolean): List =>
  list.map((part) => (part.id === id ? { id, on } : part));

/** Nothing, while it is as the overlay has it by itself. */
export function toSave(list: List, known: List): PartChoice[] | null {
  const said = (some: List) => JSON.stringify(some.map(({ id, on }) => [id, on]));
  return said(list) === said(known) ? null : list.map(({ id, on }) => ({ id, on }));
}
