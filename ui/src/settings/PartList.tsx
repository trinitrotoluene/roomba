import { useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { flushSync } from "react-dom";
import type { PartChoice } from "../bindings/PartChoice";
import { cx } from "../shared/cx";
import { arranged, knownOf, moved, toSave, turned, type KnownPart } from "./parts";
import styles from "./Settings.module.css";

/** As in the style sheet. */
const HIGH = 40;
/** Less than this is a click. */
const DRAGS = 3;

type List = readonly PartChoice[];

interface Hand {
  id: string;
  /** The list as it was. */
  was: List;
  /** By the mouse: how far it has gone. */
  far: number | null;
}

/** The parts of the overlay's panel in their order, each with its switch. The overlay follows at once. */
export function PartList({
  known,
  saved,
  onSave,
}: {
  known: KnownPart[];
  saved: PartChoice[] | null;
  onSave: (parts: PartChoice[] | null) => void;
}) {
  const [hand, setHand] = useState<Hand | null>(null);
  const latest = useRef<Hand | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const take = (next: Hand | null) => {
    latest.current = next;
    setHand(next);
  };
  const all = arranged(saved, known);
  const shown = knownOf(all, known);
  const indexIn = (some: List, id: string) => some.findIndex((part) => part.id === id);
  // The window's handlers outlive the drawing in which the drag began.
  const now = useRef({ all, onSave });
  useLayoutEffect(() => {
    now.current = { all, onSave };
  });
  const save = (next: List) => {
    if (JSON.stringify(next) !== JSON.stringify(now.current.all)) {
      now.current.onSave(toSave(next, known));
    }
  };

  const down = (id: string) => (event: PointerEvent) => {
    if (event.button !== 0 || !event.isPrimary || latest.current) return;
    if (event.target instanceof Element && event.target.closest("label")) return;
    const from = event.clientY;
    const start = indexIn(shown, id);
    const move = (to: globalThis.PointerEvent) => {
      if (!to.buttons) {
        stop(true);
        return;
      }
      const most = (shown.length - 1 - start) * HIGH;
      const far = Math.max(-start * HIGH, Math.min(most, to.clientY - from));
      if (!latest.current && Math.abs(far) < DRAGS) return;
      flushSync(() => {
        take({ id, was: all, far });
        save(moved(all, known, id, start + Math.round(far / HIGH)));
      });
    };
    const stop = (isDropped: boolean) => {
      listening.abort();
      if (!isDropped && latest.current) save(all);
      take(null);
    };
    const listening = new AbortController();
    const { signal } = listening;
    window.addEventListener("pointermove", move, { signal });
    window.addEventListener("pointerup", () => stop(true), { signal });
    window.addEventListener("pointercancel", () => stop(false), { signal });
    window.addEventListener("blur", () => stop(true), { signal });
    const esc = (key: globalThis.KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.stopPropagation();
      stop(false);
    };
    window.addEventListener("keydown", esc, { signal, capture: true });
  };

  const press = (id: string) => (event: KeyboardEvent) => {
    const held = latest.current;
    const way = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    if (held && held.far !== null) return;
    if (event.key === "Enter" || event.key === " ") {
      if (!event.repeat) take(held ? null : { id, was: all, far: null });
    } else if (held && event.key === "Escape") {
      save(held.was);
      take(null);
    } else if (way) {
      const to = Math.max(0, Math.min(shown.length - 1, indexIn(shown, id) + way));
      if (held) save(moved(all, known, id, to));
      else {
        const next = shown[to];
        list.current?.querySelector<HTMLElement>(`[data-part="${next?.id ?? ""}"]`)?.focus();
      }
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <>
      <div className={styles.partsHead}>
        <span id="parts">Shown on the overlay</span>
        {toSave(all, known) && (
          <button type="button" className={styles.button} onClick={() => onSave(null)}>
            Reset
          </button>
        )}
      </div>
      <ul
        ref={list}
        aria-labelledby="parts"
        className={styles.parts}
        style={{ height: known.length * HIGH }}
      >
        {/* Always in the same order for the page, so that a row that moves is still the same one, with the focus. */}
        {known.map(({ id, name }) => {
          const isHeld = hand?.id === id;
          const far = isHeld ? hand.far : null;
          const at = indexIn(shown, id);
          const y =
            far !== null && hand ? indexIn(knownOf(hand.was, known), id) * HIGH + far : at * HIGH;
          const isOn = shown[at]?.on ?? false;
          return (
            <li
              key={id}
              className={cx(
                styles.part,
                isHeld && styles.held,
                far !== null && styles.dragged,
                !isOn && styles.isOff,
              )}
              style={{ transform: `translateY(${String(y)}px)` }}
              onPointerDown={down(id)}
            >
              <button
                type="button"
                data-part={id}
                aria-label={`Move ${name}`}
                aria-pressed={isHeld}
                onKeyDown={press(id)}
                onBlur={() => {
                  if (latest.current?.far === null) take(null);
                }}
              >
                <svg width="9" height="20" viewBox="0 0 9 20" aria-hidden>
                  <path d="M2.6 5.800h0m3.500 0h0M2.600 10h0m3.500 0h0M2.600 14.200h0m3.500 0h0" />
                </svg>
              </button>
              <span>{name}</span>
              <label className={styles.switch}>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={name}
                  checked={isOn}
                  onChange={(event) => save(turned(all, id, event.target.checked))}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !event.repeat) save(turned(all, id, !isOn));
                  }}
                />
              </label>
            </li>
          );
        })}
      </ul>
    </>
  );
}
