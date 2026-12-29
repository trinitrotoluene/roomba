import { useId } from "react";
import { cx } from "../shared/cx";
import styles from "./Settings.module.css";

/** One of a few, all of them in sight. None is lit if none is so. */
export function Choice<T extends string | number>({
  label,
  options,
  chosen,
  onChoose,
  inPairs,
}: {
  label: string;
  options: [T, string][];
  chosen: T | null;
  onChoose: (option: T) => void;
  inPairs?: boolean;
}) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className={styles.row}>
      <span>{label}</span>
      <div className={cx(styles.choice, inPairs && styles.pairs)}>
        {options.map(([option, title]) => (
          <label key={option}>
            <input
              type="radio"
              name={name}
              checked={option === chosen}
              onChange={() => onChoose(option)}
            />
            <span>{title}</span>
          </label>
        ))}
      </div>
    </div>
  );
}
