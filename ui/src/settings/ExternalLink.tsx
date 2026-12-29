import type { ReactNode } from "react";
import styles from "./Settings.module.css";

/** Opens in the browser. A button, as the page never holds the address: Rust does. */
export function ExternalLink({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" role="link" className={styles.link} onClick={onClick}>
      {children} ↗
    </button>
  );
}
