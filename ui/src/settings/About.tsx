import type { BuildInfo } from "../bindings/BuildInfo";
import type { GameState } from "../bindings/GameState";
import type { ScreensView } from "../bindings/ScreensView";
import type { SettingsView } from "../bindings/SettingsView";
import { openAbout, openLogs } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { ExternalLink } from "./ExternalLink";
import { Path } from "./Path";
import { Problem, Row } from "./Row";
import styles from "./Settings.module.css";
import { Switch } from "./Switch";
import { Update } from "./Update";
import type { UsedOptions } from "./useOptions";

export function About({
  view: { build, game, logFolder, screens, update },
  options: { shown, save, problem },
}: {
  view: SettingsView;
  options: UsedOptions;
}) {
  const [run, error] = useCommand();
  return (
    <>
      <Row label="Version">
        <span className={styles.fact}>
          {build.version}
          {build.local && " (local build)"}
        </span>
      </Row>
      <Update update={update} own={build.version} />
      <Row label="Commit">
        <span className={styles.fact}>
          {build.commit && !build.dirty ? (
            <ExternalLink onClick={() => run(() => openAbout("commit"))}>
              {commitLabel(build)}
            </ExternalLink>
          ) : (
            commitLabel(build)
          )}
        </span>
      </Row>
      <Row label="Screens">
        <span className={styles.fact}>{screensLabel(screens)}</span>
      </Row>
      <Row label="Game">
        <span className={styles.fact}>{gameLabel(game)}</span>
      </Row>
      <Switch label="Keep a log" checked={shown.log} onChange={(on) => save("log", on)} />
      <Problem text={problem("log")} />
      <Row label="Log folder">
        <button
          type="button"
          className={styles.button}
          disabled={!shown.log}
          onClick={() => run(openLogs)}
        >
          Open log folder
        </button>
        <Path path={logFolder} />
      </Row>
      <Problem text={error} />
      <p className={styles.credits}>
        This third-party overlay is powered by{" "}
        <ExternalLink onClick={() => run(() => openAbout("site"))}>rumbagh.app</ExternalLink>
        <br />
        Not affiliated with or endorsed by Clockwork Labs.
      </p>
    </>
  );
}

/** The site's own mark and day of them. Rust lets through nothing but twelve letters and digits, and a date. */
function screensLabel({ id, built, from, state }: ScreensView): string {
  const source = {
    site: "from rumbagh.app",
    trial: "trial, in this build",
    folder: "from a folder",
  }[from];
  if (id === null) return state === "unreachable" ? "Can't reach rumbagh.app" : "None yet";
  const failed = state === "failed" ? ", as newer ones failed" : "";
  // As the site calls them.
  return `${id.slice(0, 12)}, ${built ?? ""} (${source}${failed})`;
}

function gameLabel(game: GameState): string {
  switch (game.state) {
    case "notRunning":
      return "Not running";
    case "behind":
      return "In the background";
    case "inFront":
      return {
        windowed: "Windowed",
        borderless: "Borderless",
        exclusive: "Fullscreen",
        desktop: "Not running (shown on the desktop)",
      }[game.mode];
  }
}

function commitLabel({ commit, dirty }: BuildInfo): string {
  if (!commit) return "Unknown";
  const short = commit.slice(0, 7);
  return dirty ? `${short} (with local changes)` : short;
}
