import styles from "./Settings.module.css";

/** A folder in one line. Without room for all of it the middle is cut, but copying it still gives the whole. */
export function Path({ path }: { path: string }) {
  // Its last two names say which folder it is.
  const end = /(?:[\\/][^\\/]*){0,2}$/.exec(path)?.[0] ?? "";
  return (
    <span className={styles.path}>
      <span style={{ maxWidth: `calc(100% - ${end.length}ch)` }}>
        {path.slice(0, path.length - end.length)}
      </span>
      {end}
    </span>
  );
}
