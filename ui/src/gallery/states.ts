// Every state worth looking at, one entry each, as the views Rust would send. Invented names and ids
// only. `pnpm shots` saves a picture of each.
import type { BuildInfo } from "../bindings/BuildInfo";
import type { GameMode } from "../bindings/GameMode";
import type { ScreensView } from "../bindings/ScreensView";
import type { SettingsView } from "../bindings/SettingsView";
import type { UpdateState } from "../bindings/UpdateState";
import type { UpdateView } from "../bindings/UpdateView";

const release: BuildInfo = {
  version: "0.1.0",
  commit: "0123456789abcdef0123456789abcdef01234567",
  dirty: false,
  local: false,
};

const parts = [
  { id: "earnings", on: true },
  { id: "stamina", on: true },
  { id: "items", on: true },
];

const settings: SettingsView = {
  account: { state: "signedIn", name: "Wrenna", saved: true },
  options: {
    place: { corner: "topRight", x: 0, y: 0, wide: null, high: null },
    movement: "fluid",
    look: { theme: "system", clear: 4, size: 100 },
    parts: null,
    craftXp: true,
    alerts: {
      stamina: true,
      hunger: true,
      sales: true,
      plans: true,
      passive: true,
      site: true,
      whileHidden: true,
    },
    sound: { chime: "warm", volume: 100 },
    log: false,
  },
  hotkeys: {
    lookup: { keys: "F7", state: "off", unusable: null },
    interact: { keys: "F8", state: "off", unusable: null },
    hide: { keys: "F9", state: "off", unusable: null },
  },
  parts: [],
  characters: [],
  startsWithWindows: false,
  build: release,
  game: { state: "notRunning" },
  section: "general",
  sentThere: 0,
  update: {
    state: { kind: "newest", works: true },
    lookedAtMs: null,
    marked: false,
    news: null,
  },
  screens: { id: "4f1c0de2ab37", built: "2026-01-02", from: "site", state: "newest" },
  logFolder: "%LOCALAPPDATA%\\app.rumbagh.overlay\\logs",
  notice: null,
};
const withScreens = (screens: Partial<ScreensView>): SettingsView => ({
  ...settings,
  section: "about",
  screens: { ...settings.screens, ...screens },
});
const version = "0.2.0";
const updating = (state: UpdateState, more: Partial<UpdateView> = {}): SettingsView => ({
  ...settings,
  section: "about",
  update: { ...settings.update, lookedAtMs: new Date().setHours(14, 2), state, ...more },
});
const inFront = (mode: GameMode) => ({ state: "inFront", mode }) as const;

const states: Record<string, SettingsView> = {
  general: { ...settings, startsWithWindows: true },
  overlay: { ...settings, section: "overlay", parts },
  "overlay-by-hand": {
    ...settings,
    parts,
    section: "overlay",
    options: {
      ...settings.options,
      place: { corner: "bottomLeft", x: 40, y: 0, wide: null, high: null },
      movement: "calm",
      parts: [
        { id: "items", on: true },
        { id: "later", on: true },
        { id: "earnings", on: false },
        { id: "stamina", on: true },
      ],
    },
  },
  look: { ...settings, section: "look" },
  notifications: {
    ...settings,
    section: "notifications",
    options: {
      ...settings.options,
      alerts: {
        stamina: false,
        hunger: true,
        sales: true,
        plans: true,
        passive: true,
        site: false,
        whileHidden: true,
      },
    },
  },
  "notifications-characters": {
    ...settings,
    section: "notifications",
    characters: [
      { id: "1", name: "Wrenna", alerts: true },
      { id: "2", name: "Miri", alerts: false },
      { id: "3", name: "Bartholomew of the Outer Reaches and Beyond the Sea", alerts: true },
    ],
  },
  "notifications-characters-off": {
    ...settings,
    section: "notifications",
    options: {
      ...settings.options,
      alerts: {
        stamina: false,
        hunger: false,
        sales: true,
        plans: true,
        passive: true,
        site: true,
        whileHidden: true,
      },
    },
    characters: [
      { id: "1", name: "Wrenna", alerts: true },
      { id: "2", name: "Miri", alerts: false },
    ],
  },
  keys: { ...settings, section: "keys" },
  "signed-in": { ...settings, section: "account" },
  "signed-in-nameless": {
    ...settings,
    section: "account",
    account: { state: "signedIn", name: null, saved: true },
  },
  "signed-in-unsaved": {
    ...settings,
    section: "account",
    account: { state: "signedIn", name: "Wrenna", saved: false },
  },
  "signed-out": {
    ...settings,
    section: "account",
    account: { state: "signedOut", reason: null },
  },
  "signed-out-reason": {
    ...settings,
    section: "account",
    account: { state: "signedOut", reason: "You've been signed out. Sign in again." },
  },
  approving: {
    ...settings,
    section: "account",
    account: { state: "approving", address: null },
  },
  "approving-no-browser": {
    ...settings,
    section: "account",
    account: {
      state: "approving",
      address: `https://rumbagh.app/overlay/sign-in#${"4f2a91c07be35d68".repeat(4)}.49731`,
    },
  },
  "not-approved-in-time": {
    ...settings,
    section: "account",
    account: { state: "signedOut", reason: "You didn't approve it within 15 minutes." },
  },
  "signing-in": { ...settings, section: "account", account: { state: "signingIn" } },
  about: { ...settings, section: "about", game: inFront("exclusive") },
  "about-local": {
    ...settings,
    section: "about",
    options: { ...settings.options, log: true },
    build: { ...release, dirty: true, local: true },
    logFolder:
      "D:\\Profiles\\Wrenna of the Long Name\\Application Data\\Local\\app.rumbagh.overlay\\logs",
    game: inFront("desktop"),
  },
  "keys-taken": {
    ...settings,
    section: "keys",
    hotkeys: {
      lookup: { keys: "F7", state: "taken", unusable: null },
      interact: { keys: "Ctrl+Shift+F8", state: "ready", unusable: null },
      hide: { keys: "F9", state: "taken", unusable: null },
    },
  },
  "keys-unusable": {
    ...settings,
    section: "keys",
    hotkeys: {
      lookup: { keys: "F7", state: "ready", unusable: "Ctrl+Lookup" },
      interact: { keys: "F8", state: "taken", unusable: "The big red button beside Enter" },
      hide: { keys: "F9", state: "ready", unusable: null },
    },
  },
  "update-none": updating({ kind: "newest", works: true }),
  "update-not-set-up": updating({ kind: "notSetUp" }),
  "update-looking": updating({ kind: "looking" }),
  "update-look-failed": updating({ kind: "lookFailed" }),
  "update-found": updating({ kind: "found", version, reason: "ordinary" }),
  "update-found-security": updating({ kind: "found", version, reason: "security" }),
  "update-needed": updating({ kind: "found", version, reason: "needed" }),
  "update-needed-none-yet": updating({ kind: "newest", works: false }),
  "update-downloading": updating({ kind: "downloading", version, percent: 60 }),
  "update-installing": updating({ kind: "installing", version }),
  "update-not-downloaded": updating({ kind: "failed", version, why: "notDownloaded" }),
  "update-not-ours": updating({ kind: "failed", version, why: "notOurs" }),
  "update-not-installed": updating({ kind: "failed", version, why: "notInstalled" }),
  "update-news": updating(
    { kind: "newest", works: true },
    {
      news: {
        version: "0.1.0",
        items: [
          "The overlay can be moved anywhere on the game",
          "The overlay says when a version no longer works, and how to update, whichever way it came to be that old",
        ],
      },
    },
  ),
  "update-marked": {
    ...updating({ kind: "found", version, reason: "ordinary" }, { marked: true }),
    section: "general",
  },
  notice: {
    ...settings,
    notice: "Your settings couldn't be read. What you change now is lost when the overlay closes.",
  },
  "screens-none": withScreens({ id: null, built: null, state: "unreachable" }),
  "screens-failed": withScreens({ state: "failed" }),
  "screens-trial": withScreens({ from: "trial" }),
  "screens-old": {
    ...withScreens({ state: "forNewer" }),
    notice: "The overlay is out of date. Update it in About.",
  },
};

/** What has the most of a theme in it. */
const IN_THEMES = [
  "look",
  "overlay-by-hand",
  "notifications-characters",
  ...Object.keys(states).filter((name) => name.startsWith("update-")),
];
const inThemes = ["rumterm", "dusk", "dawn", "contrast"].flatMap((theme) =>
  IN_THEMES.flatMap((name) => {
    const view = states[name];
    const look = { theme, clear: 20, size: 115 };
    return view
      ? [[`${theme}-${name}`, { ...view, options: { ...view.options, look } }] as const]
      : [];
  }),
);

export const settingsStates: Record<string, SettingsView> = {
  ...states,
  ...Object.fromEntries(inThemes),
};
