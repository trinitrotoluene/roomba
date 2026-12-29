import { type KeyboardEvent, useEffect, useEffectEvent, useRef, useState } from "react";
import type { Section } from "../bindings/Section";
import type { SettingsView } from "../bindings/SettingsView";
import { closeSettings, saveSection } from "../ipc";
import { resolve } from "../shared/look";
import { dressOf, themeOf } from "../shared/themes";
import { useCommand } from "../shared/useCommand";
import { About } from "./About";
import { Account } from "./Account";
import { General } from "./General";
import { Keys } from "./Keys";
import { Look } from "./Look";
import { Notifications } from "./Notifications";
import { Overlay } from "./Overlay";
import { Problem } from "./Row";
import { named } from "./parts";
import styles from "./Settings.module.css";
import { useDark } from "./useDark";
import { useOptions } from "./useOptions";

const SECTIONS: [Section, string][] = [
  ["general", "General"],
  ["overlay", "Overlay"],
  ["look", "Look"],
  ["notifications", "Notifications"],
  ["keys", "Keys"],
  ["account", "Account"],
  ["about", "About"],
];

export function Settings({ view }: { view: SettingsView }) {
  const [section, setSection] = useState(view.section);
  // The program itself wants another: the player came by a mark, or by the tray's item.
  const [sentThere, setSentThere] = useState(view.sentThere);
  if (sentThere !== view.sentThere) {
    setSentThere(view.sentThere);
    setSection(view.section);
  }
  // Here, for what is being saved to outlive a change of the section.
  const options = useOptions(view.options);
  const { theme } = themeOf(resolve(options.shown.look, useDark()));
  const [run, error] = useCommand();
  const close = useEffectEvent((event: globalThis.KeyboardEvent) => {
    if (event.key === "Escape" && !event.defaultPrevented) run(closeSettings);
  });
  useEffect(() => {
    // Not on an element: nothing has the focus once the button that had it is gone.
    const keyDown = (event: globalThis.KeyboardEvent) => close(event);
    window.addEventListener("keydown", keyDown);
    return () => window.removeEventListener("keydown", keyDown);
  }, []);
  const open = (next: Section) => {
    setSection(next);
    run(() => saveSection(next));
  };
  return (
    <div className={styles.window} {...dressOf(theme)}>
      {view.notice && (
        <p role="alert" className={styles.notice}>
          {view.notice}
        </p>
      )}
      <Tabs section={section} marked={view.update.marked ? "about" : null} onOpen={open} />
      <main
        key={section}
        role="tabpanel"
        className={styles.page}
        aria-labelledby={`tab-${section}`}
      >
        <h1>{SECTIONS.find(([name]) => name === section)?.[1]}</h1>
        {section === "general" && <General startsWithWindows={view.startsWithWindows} />}
        {section === "overlay" && <Overlay options={options} known={named(view.parts)} />}
        {section === "look" && <Look options={options} />}
        {section === "notifications" && (
          <Notifications options={options} characters={view.characters} />
        )}
        {section === "keys" && <Keys hotkeys={view.hotkeys} />}
        {section === "account" && <Account account={view.account} />}
        {section === "about" && <About view={view} options={options} />}
        <Problem text={error} />
      </main>
    </div>
  );
}

/** The arrows go from one to the next, which opens it, and Tab into the page. */
function Tabs({
  section,
  marked,
  onOpen,
}: {
  section: Section;
  marked: Section | null;
  onOpen: (section: Section) => void;
}) {
  const list = useRef<HTMLElement>(null);
  const focus = (index: number) => {
    const tab = list.current?.children[index];
    if (tab instanceof HTMLElement) tab.focus({ preventScroll: true });
  };
  const at = SECTIONS.findIndex(([name]) => name === section);
  // The window opens for this alone.
  const first = useRef(at);
  useEffect(() => focus(first.current), []);
  const go = (event: KeyboardEvent) => {
    const to = {
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      Home: 0,
      End: SECTIONS.length - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    const next = SECTIONS[to];
    if (!next) return;
    onOpen(next[0]);
    focus(to);
  };
  return (
    <nav ref={list} role="tablist" aria-orientation="vertical" className={styles.tabs}>
      {SECTIONS.map(([name, title]) => (
        <button
          key={name}
          id={`tab-${name}`}
          type="button"
          role="tab"
          aria-selected={name === section}
          tabIndex={name === section ? 0 : -1}
          onClick={() => onOpen(name)}
          onKeyDown={go}
        >
          {title}
          {name === marked && <i role="img" aria-label="New" className={styles.mark} />}
        </button>
      ))}
    </nav>
  );
}
