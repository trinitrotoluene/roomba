import type { ReactNode } from "react";
import { Settings } from "../settings/Settings";
import { cx } from "../shared/cx";
import styles from "./Gallery.module.css";
import { settingsStates } from "./states";

export function Gallery() {
  return (
    <main className={styles.page}>
      <h1>Settings</h1>
      <div className={styles.row}>
        {Object.entries(settingsStates).map(([name, view]) => (
          <Frame key={name} name={`settings-${name}`} size={styles.settings}>
            <Settings view={view} />
          </Frame>
        ))}
      </div>
    </main>
  );
}

interface FrameProps {
  name: string;
  size: string | undefined;
  children: ReactNode;
}

/** A state at its window's real size. */
function Frame({ name, size, children }: FrameProps) {
  return (
    <figure className={styles.figure}>
      <figcaption>{name}</figcaption>
      <div className={cx(styles.frame, size)} data-shot={name}>
        {children}
      </div>
    </figure>
  );
}
