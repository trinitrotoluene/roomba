import type { ReactNode } from "react";
import styles from "./Settings.module.css";

/** One setting, or one fact: what it is, and at the other end its control. */
export function Row({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className={styles.row}>
      <span>{label}</span>
      {children}
    </div>
  );
}

/** Why the last change didn't work. */
export function Problem({ text }: { text: string | null | undefined }) {
  return (
    text && (
      <p role="alert" className={styles.bad}>
        {text}
      </p>
    )
  );
}
