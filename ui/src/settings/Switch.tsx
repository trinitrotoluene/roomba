import { cx } from "../shared/cx";
import styles from "./Settings.module.css";

export function Switch({
  label,
  checked,
  isUsed = true,
  onChange,
}: {
  label: string;
  checked: boolean;
  /** What it is part of is on. */
  isUsed?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className={cx(styles.row, styles.switch)}>
      <span>{label}</span>
      <input
        type="checkbox"
        role="switch"
        checked={checked}
        disabled={!isUsed}
        onChange={(event) => onChange(event.target.checked)}
        onKeyDown={(event) => {
          // A checkbox knows only the space bar.
          if (event.key === "Enter" && !event.repeat) onChange(!checked);
        }}
      />
    </label>
  );
}
