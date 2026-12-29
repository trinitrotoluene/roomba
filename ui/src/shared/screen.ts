// Shows a screen of the site's (contract/interface), which Rust fetches and serves beside our own files. Until there is one,
// a line of ours says how that goes.
import type { ScreensView } from "../bindings/ScreensView";
import { getScreens, reportProblem, tellScreens, toUiError } from "../ipc";
import { resolve, prefersDark, AUTOMATIC, type Shown as ShownLook } from "./look";
import "./page";
import styles from "./screen.module.css";
import { dressOf, themeOf } from "./themes";

const ASK_MS = 2_000;
/** A screen that has done nothing wrong for so long works. */
const WORKS_MS = 10_000;

const WAITING: Record<ScreensView["state"], string> = {
  getting: "Getting the overlay's screens…",
  newest: "Getting the overlay's screens…",
  unreachable: "Can't reach rumbagh.app. Trying again.",
  failed: "Couldn't show the overlay. Trying again.",
  forNewer: "The overlay is out of date. Update it in Settings, About.",
};

const AUTOMATIC_LOOK = { theme: AUTOMATIC.id, clear: AUTOMATIC.clear };

type Mount<Host> = (root: HTMLElement, host: Host) => () => void;

/** For the host: what it can do to the screen it serves. */
export interface Shown {
  gaveUp: (text: string) => void;
  /** Puts the screen in anew, so that nothing it kept is left. */
  restart: () => void;
}

interface Looks {
  watchLook?: (onLook: (look: ShownLook) => void) => () => void;
}

interface Screen<Host> {
  name: "overlay" | "search";
  createHost: (shown: Shown) => Host;
  /** What the player reads if it can't be shown. */
  failed: string;
}

export function show<Host extends Looks>({ name, createHost, failed }: Screen<Host>): void {
  const page = document.body;
  let id: string | null = null;
  let put: (() => void) | null = null;
  let remove: (() => void) | null = null;
  let isOver = false;
  let look: ShownLook | null = null;
  let line: HTMLElement | null = null;

  const report = (error: unknown) => reportProblem(toUiError(error).message);
  const takeAway = () => {
    try {
      remove?.();
    } catch (error) {
      report(error);
    }
    remove = null;
  };
  /** Unseen until the look is known, but for one that says that all is over. */
  const dress = () => {
    if (!line) return;
    line.hidden = !look && !isOver;
    const { theme } = themeOf(look ?? resolve(AUTOMATIC_LOOK, prefersDark().matches));
    for (const [name, value] of Object.entries(dressOf(theme).style))
      line.style.setProperty(name, String(value));
  };
  const say = (text: string) => {
    line = document.createElement("p");
    line.className = styles.line ?? "";
    line.textContent = text;
    dress();
    page.replaceChildren(line);
  };

  /** In place of a screen that can't be shown. If there is another that worked, Rust loads the page again with that. */
  const gaveUp = (text: string) => {
    reportProblem(`The ${name} gave up: ${text}`);
    if (isOver) return;
    isOver = true;
    if (id !== null) tellScreens(id, false).catch(report);
    // Not at once: the screen may be telling us in the middle of drawing.
    setTimeout(() => {
      takeAway();
      say(failed);
    });
  };
  const restart = () => {
    try {
      put?.();
    } catch (error) {
      gaveUp(toUiError(error).message);
    }
  };

  const load = async () => {
    const host = createHost({ gaveUp, restart });
    host.watchLook?.((now) => {
      look = now;
      dress();
    });
    const [found] = await Promise.all([waitForScreens(say), loadFont()]);
    id = found;
    const mount = await loadMount<Host>(found, name);
    put = () => {
      // It may have given up already, if no view can be had.
      if (isOver) return;
      takeAway();
      line = null;
      const root = document.createElement("div");
      root.className = styles.screen ?? "";
      page.replaceChildren(root);
      remove = mount(root, host);
    };
    // One that nobody catches, while it is on trial. Without an `error` it is only a note of the browser's.
    const trial = new AbortController();
    const caught = ({ error, message }: ErrorEvent) => {
      if (error) gaveUp(message);
    };
    window.addEventListener("error", caught, trial);
    put();
    setTimeout(() => {
      trial.abort();
      if (!isOver) tellScreens(found, true).catch(report);
    }, WORKS_MS);
  };
  load().catch((error: unknown) => gaveUp(toUiError(error).message));
}

/** The id of those to load. */
async function waitForScreens(say: (text: string) => void): Promise<string> {
  for (;;) {
    const { id, state } = await getScreens();
    if (id !== null) return id;
    say(WAITING[state]);
    await new Promise((resolve) => setTimeout(resolve, ASK_MS));
  }
}

async function loadMount<Host>(id: string, name: string): Promise<Mount<Host>> {
  const address = `/screens/${id}/${name}`;
  const [, screen] = await Promise.all([
    loadStyles(`${address}.css`),
    import(/* @vite-ignore */ `${address}.js`) as Promise<{ mount: Mount<Host> }>,
  ]);
  return screen.mount;
}

function loadStyles(address: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = address;
    link.onload = () => resolve();
    link.onerror = () => reject(new Error("The styles couldn't be loaded."));
    document.head.append(link);
  });
}

/** A screen measures its text, so the fonts of all its themes are there before it. */
async function loadFont() {
  const weights = ["Roboto Mono", "Onest", "Josefin Sans"].flatMap((font) =>
    [400, 600].map((weight) => document.fonts.load(`${weight} 13px "${font}"`)),
  );
  await Promise.all(weights).catch((error: unknown) => {
    reportProblem(`The font: ${toUiError(error).message}`);
  });
}
