import { useEffect, useId, useRef, useState } from "react";
import { AUTOMATIC, chosenOf, resolve } from "../shared/look";
import { dressOf, themeOf, themes, type Theme } from "../shared/themes";
import { Choice } from "./Choice";
import { Problem } from "./Row";
import styles from "./Settings.module.css";
import { useDark } from "./useDark";
import type { UsedOptions } from "./useOptions";

const SIZES: [number, string][] = [90, 100, 115, 130].map((size) => [size, `${size}%`]);

/** How the overlay, the search and this window look. */
export function Look({ options: { shown, save, isSaving, problem } }: { options: UsedOptions }) {
  const { look } = shown;
  const { clear } = themeOf(resolve(look, useDark()));
  const chosen = chosenOf(look.theme);
  const [wanted, setWanted] = useClear(clear, isSaving, (next) =>
    save("look", { ...look, theme: chosen.id, clear: next }),
  );
  return (
    <>
      <Tiles
        chosen={chosen.id}
        onChoose={({ id, clear }) => {
          setWanted(null);
          save("look", { ...look, theme: id, clear });
        }}
      />
      <label className={styles.row}>
        <span>See-through</span>
        <input
          type="range"
          min={0}
          max={chosen.most}
          value={wanted ?? clear}
          onChange={(event) => setWanted(event.target.valueAsNumber)}
        />
      </label>
      <Choice
        label="Size"
        options={SIZES}
        chosen={look.size}
        onChoose={(size) => save("look", { ...look, size })}
      />
      <Problem text={problem("look")} />
    </>
  );
}

/** While the slider moves only its newest place is saved, once the one before it is: the overlay keeps up with the hand. */
function useClear(clear: number, isSaving: boolean, save: (clear: number) => void) {
  const [wanted, setWanted] = useState<number | null>(null);
  const sent = useRef<number | null>(null);
  useEffect(() => {
    if (wanted === null) sent.current = null;
    else if (!isSaving && wanted !== sent.current && (sent.current !== null || wanted !== clear)) {
      sent.current = wanted;
      save(wanted);
    }
  });
  return [wanted, setWanted] as const;
}

/** The themes, each as a little of the overlay over a little of the game. */
function Tiles({
  chosen,
  onChoose,
}: {
  chosen: string;
  onChoose: (theme: Pick<Theme, "id" | "clear">) => void;
}) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label="Theme" className={styles.tiles}>
      {[AUTOMATIC, ...themes].map((theme) => (
        <label key={theme.id}>
          <input
            type="radio"
            name={name}
            checked={theme.id === chosen}
            onChange={() => onChoose(theme)}
          />
          <span className={styles.tile}>
            <span className={styles.sky} aria-hidden>
              {"dusk" in theme ? (
                <>
                  <Mini theme={theme.dusk} />
                  <Mini theme={theme.dawn} />
                </>
              ) : (
                <Mini theme={theme} />
              )}
            </span>
            {theme.name}
          </span>
        </label>
      ))}
    </div>
  );
}

function Mini({ theme }: { theme: Theme }) {
  return (
    <span className={styles.mini} {...dressOf(theme)}>
      <b>16,204hc</b>
      <i />
    </span>
  );
}
