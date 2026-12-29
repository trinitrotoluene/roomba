import type { ReactNode } from "react";
import type { NewsView } from "../bindings/NewsView";
import type { UpdateFailure } from "../bindings/UpdateFailure";
import type { UpdateReason } from "../bindings/UpdateReason";
import type { UpdateView } from "../bindings/UpdateView";
import type { UpdateWish } from "../bindings/UpdateWish";
import { openAbout, update } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { ExternalLink } from "./ExternalLink";
import { Problem, Row } from "./Row";
import styles from "./Settings.module.css";

const WHY: Record<UpdateFailure, (version: string, own: string) => string> = {
  notDownloaded: (version) => `${version} couldn't be downloaded.`,
  notOurs: (version, own) =>
    `${version} isn't signed with the right key, so it wasn't installed. You still have ${own}.`,
  notInstalled: (version, own) => `${version} couldn't be installed. You still have ${own}.`,
};

const REASON: Record<UpdateReason, (version: string, own: string) => string> = {
  ordinary: (version) => `${version} is out`,
  security: (version) => `${version} fixes a security problem`,
  needed: (version, own) => `${own} no longer works. ${version} replaces it.`,
};

/** How it stands with a new version, and what is new in this one. */
export function Update({ update: { state, lookedAtMs, news }, own }: Props) {
  const [run, error] = useCommand();
  const button = (title: string, wish: UpdateWish) => (
    <button type="button" className={styles.button} onClick={() => run(() => update(wish))}>
      {title}
    </button>
  );
  const page = (title: string) => (
    <ExternalLink onClick={() => run(() => openAbout("release"))}>{title}</ExternalLink>
  );
  return (
    <>
      {row()}
      <Problem text={error} />
      {news && <News news={news} />}
    </>
  );

  function row(): ReactNode {
    switch (state.kind) {
      case "notSetUp":
        return <Row label="Updates aren't set up in this build">{null}</Row>;
      case "newest":
        if (!state.works) {
          return (
            <Row
              label={<Warning>{own} no longer works. A new version isn&apos;t out yet.</Warning>}
            >
              <span className={styles.beside}>{button("Check now", "look")}</span>
            </Row>
          );
        }
        return (
          <Row
            label={
              lookedAtMs === null
                ? "Not checked for updates yet"
                : `Up to date (checked at ${time(lookedAtMs)})`
            }
          >
            {button("Check now", "look")}
          </Row>
        );
      case "looking":
        return <Row label="Checking for updates">{null}</Row>;
      case "lookFailed":
        return (
          <Row label={<Bad>Couldn&apos;t reach GitHub</Bad>}>{button("Try again", "look")}</Row>
        );
      case "found": {
        const text = REASON[state.reason](state.version, own);
        return (
          <Row label={state.reason === "needed" ? <Warning>{text}</Warning> : text}>
            <span className={styles.beside}>
              {page("What's new")}
              {button(
                state.atOnce ? `Update to ${state.version}` : "Update when I close the game",
                "install",
              )}
            </span>
          </Row>
        );
      }
      case "waiting":
        return (
          <Row label={`${state.version} installs when you close the game`}>
            <span className={styles.beside}>
              {page("What's new")}
              {button("Cancel", "cancel")}
            </span>
          </Row>
        );
      case "downloading":
        return (
          <Row label={`Downloading ${state.version}`}>
            <span className={styles.beside}>
              <progress
                className={styles.progress}
                aria-label="Downloaded"
                max={100}
                value={state.percent}
              />
              {button("Cancel", "cancel")}
            </span>
          </Row>
        );
      case "installing":
        return <Row label={`Installing ${state.version}`}>{null}</Row>;
      case "failed":
        return (
          <Row label={<Bad>{WHY[state.why](state.version, own)}</Bad>}>
            <span className={styles.beside}>
              {/* Whoever changed the file may have changed what lies there too. */}
              {state.why !== "notOurs" && page("Download it yourself")}
              {button("Try again", "install")}
            </span>
          </Row>
        );
    }
  }
}

interface Props {
  update: UpdateView;
  /** This version. */
  own: string;
}

const Bad = ({ children }: { children: ReactNode }) => (
  <span role="alert" className={styles.badly}>
    {children}
  </span>
);

const Warning = ({ children }: { children: ReactNode }) => (
  <span className={styles.warning}>{children}</span>
);

function News({ news: { version, items } }: { news: NewsView }) {
  return (
    <section className={styles.news}>
      <h2>New in {version}</h2>
      <ul>
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
    </section>
  );
}

/** With the day if it isn't today. */
function time(ms: number): string {
  const at = new Date(ms);
  const isToday = at.toDateString() === new Date().toDateString();
  return at.toLocaleString("en-GB", {
    ...(isToday ? {} : { weekday: "long" }),
    hour: "2-digit",
    minute: "2-digit",
  });
}
