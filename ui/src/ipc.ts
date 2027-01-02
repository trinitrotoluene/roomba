// The only file that imports @tauri-apps/api. Commands and views are typed here by hand, from the
// types Rust generates in bindings/.
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { Area } from "../../contract/interface/host";
import type { PinnedPlan, PlanFilter } from "../../contract/interface/view";
import type { CardLink } from "./bindings/CardLink";
import type { CatalogueItem } from "./bindings/CatalogueItem";
import type { HotkeyName } from "./bindings/HotkeyName";
import type { KeyPress } from "./bindings/KeyPress";
import type { LookupView } from "./bindings/LookupView";
import type { OptionsView } from "./bindings/OptionsView";
import type { OverlayView } from "./bindings/OverlayView";
import type { PartChoice } from "./bindings/PartChoice";
import type { Place } from "./bindings/Place";
import type { PlanView } from "./bindings/PlanView";
import type { ScreensView } from "./bindings/ScreensView";
import type { Section } from "./bindings/Section";
import type { SettingsView } from "./bindings/SettingsView";
import type { UiError } from "./bindings/UiError";
import type { UpdateWish } from "./bindings/UpdateWish";

/** The view each bundled window shows, by the window's label. */
export interface Views {
  overlay: OverlayView;
  lookup: LookupView;
  settings: SettingsView;
}

/** What Rust tells this page (src-tauri/src/bridge.rs). */
type Message<W extends keyof Views> =
  | { kind: "view"; it: Views[W] }
  | { kind: "plan"; it: PlanView | null }
  | { kind: "key"; it: KeyPress };

let onPlanView: ((plan: PlanView | null) => void) | null = null;
let onKeyPress: ((press: KeyPress) => void) | null = null;
/** Rust knows where to tell us. */
let hears: Promise<unknown> = Promise.resolve();

/** Hands over the window's view now and each time it changes, until the returned function is called. */
export function watchView<W extends keyof Views>(
  label: W,
  onView: (view: Views[W]) => void,
  onError: (error: UiError) => void,
): () => void {
  const watching = new AbortController();
  void follow(label, watching.signal, onView).catch((error: unknown) => {
    if (!watching.signal.aborted) onError(toUiError(error));
  });
  return () => {
    watching.abort();
  };
}

async function follow<W extends keyof Views>(
  label: W,
  signal: AbortSignal,
  onView: (view: Views[W]) => void,
): Promise<void> {
  // A page opened in a plain browser has no app behind it: use gallery.html there.
  if (!isTauri()) throw new Error(`${label}.html only works inside the app.`);

  // Rust takes the channel before it answers, so that no change is missed; what comes by it is newer than the answer.
  let changed = false;
  const channel = new Channel<Message<W>>((message) => {
    if (message.kind === "plan") onPlanView?.(message.it);
    else if (message.kind === "key") onKeyPress?.(message.it);
    else {
      changed = true;
      if (!signal.aborted) onView(message.it);
    }
  });
  const asked = invoke<Views[W]>("get_view", { channel });
  hears = asked;
  const view = await asked;
  // Set by the channel while we waited, which the type checker can't see.
  if (!(changed as boolean) && !signal.aborted) onView(view);
}

/** Hands over the pinned plan, without its figures, now and each time it changes, for as long as the page lives. After `watchView`. */
export function watchPlanView(
  onPlan: (plan: PlanView | null) => void,
  onError: (error: unknown) => void,
): void {
  let changed = false;
  onPlanView = (plan) => {
    changed = true;
    onPlan(plan);
  };
  hears
    .then(getPlan)
    .then((plan) => {
      if (!changed) onPlan(plan);
    })
    .catch(onError);
}

/** With its figures. */
export function getPlan(): Promise<(PinnedPlan & PlanView) | null> {
  return invoke("get_plan");
}

/** None: nothing is pinned any more. */
export function pinPlan(slug: string | null): Promise<void> {
  return invoke("pin_plan", { slug });
}

export function setPlanFilter({ skills, tiers }: PlanFilter): Promise<void> {
  return invoke("set_plan_filter", { skills, tiers });
}

/** Makes and pins one of so many of the item, and returns its slug. */
export function makePlan(item: string, quantity: number): Promise<string> {
  return invoke("make_plan", { item, quantity });
}

export function setPlanTarget(slug: string, item: string, quantity: number): Promise<void> {
  return invoke("set_plan_target", { slug, item, quantity });
}

export function deletePlan(slug: string): Promise<void> {
  return invoke("delete_plan", { slug });
}

/** The search opens with the pinned plan, and the player is done with the overlay. */
export function openPlan(): Promise<void> {
  return invoke("open_plan");
}

/** `keep`: with what is gathered without one. How it goes is in the view. */
export function startSession(keep: boolean): Promise<void> {
  return invoke("start_session", { keep });
}

export function endSession(): Promise<void> {
  return invoke("end_session");
}

/** `atMs` as the page saw it: one with a newer time stays. */
export function dismissNotices(seen: { id: string; atMs: number }[]): Promise<void> {
  return invoke("dismiss_notices", { seen });
}

/** Opens a page of the site in the player's browser; Rust knows its address. */
export function openLink(link: { kind: CardLink }): Promise<void> {
  return invoke("open_link", { link });
}

/** Where the overlay is drawn, for the mouse to be the game's elsewhere. None: the page can't go on. */
export function reportArea(area: Area | null): Promise<void> {
  return invoke("report_area", { area });
}

export function savePlace(place: Place): Promise<void> {
  return invoke("save_place", { place });
}

/** The panel's parts in the player's order. None: in their own again. */
export function saveParts(parts: PartChoice[] | null): Promise<void> {
  return invoke("save_parts", { parts });
}

/** Which screens to load. */
export function getScreens(): Promise<ScreensView> {
  return invoke("get_screens");
}

/** Whether they could be shown. */
export function tellScreens(id: string, work: boolean): Promise<void> {
  return invoke("tell_screens", { id, work });
}

/** The parts there are, for settings to list. */
export function tellParts(parts: PartChoice[]): Promise<void> {
  return invoke("tell_parts", { parts });
}

/** Whether the overlay's sounds can be heard, by how the last one went. */
export function tellSounds(sounds: boolean): Promise<void> {
  return invoke("tell_parts", { sounds });
}

/** The player is done with the overlay, as after F8. */
export function leaveOverlay(): Promise<void> {
  return invoke("leave_overlay");
}

/** The player is done with the overlay, and opens settings from it. */
export function openSettings(): Promise<void> {
  return invoke("open_settings");
}

/** Hears the overlay's keys for as long as the page lives. They come only while the player uses it. */
export function listenToKeys(onKey: (press: KeyPress) => void): void {
  onKeyPress = onKey;
}

/** Every item. Waits until there are some, and rejects with a word of `ReadFailure`, as does `read`. */
export function loadCatalogue(): Promise<CatalogueItem[]> {
  return invoke("catalogue");
}

/** Asks the site one of the queries that Rust has (contract/reads), by its name. */
export function read(name: string, variables: Record<string, unknown>): Promise<unknown> {
  return invoke("read", { name, variables });
}

/** Opens the page of something found in the player's browser; Rust makes its address. */
export function openSitePage(page: { kind: string; id: string }): Promise<void> {
  return invoke("open_site_page", { page });
}

export function saveSettings(options: OptionsView): Promise<void> {
  return invoke("save_settings", { options });
}

/** The keyboard goes back to the game. */
export function closeSettings(): Promise<void> {
  return invoke("close_settings");
}

/** For the next time settings opens. */
export function saveSection(section: Section): Promise<void> {
  return invoke("save_section", { section });
}

/** While it is so, the program's own keys reach the page as any other. */
export function listenForKey(on: boolean): Promise<void> {
  return invoke("listen_for_key", { on });
}

/** Whether the stamina of one character is worth an alert. */
export function saveCharacter(id: string, alerts: boolean): Promise<void> {
  return invoke("save_character", { id, alerts });
}

/** Rejects if it can't be had: then the old one stays. */
export function saveKey(name: HotkeyName, keys: string): Promise<void> {
  return invoke("save_key", { name, keys });
}

export function startWithWindows(on: boolean): Promise<void> {
  return invoke("start_with_windows", { on });
}

export function signIn(): Promise<void> {
  return invoke("sign_in");
}

export function signOut(): Promise<void> {
  return invoke("sign_out");
}

/** What the player clicked about a new version. How it goes is in the view. */
export function update(wish: UpdateWish): Promise<void> {
  return invoke("update", { wish });
}

/** The page of the site, of the commit this program was built from, or of the newest version. Rust knows their addresses. */
export function openAbout(link: "site" | "commit" | "release"): Promise<void> {
  return invoke("open_about", { link });
}

export function openLogs(): Promise<void> {
  return invoke("open_logs");
}

export function closeLookup(): Promise<void> {
  return invoke("close_lookup");
}

/** Tells the log of an error in the page: a release has no developer tools to show it. */
export function reportProblem(text: string): void {
  // Nowhere left to tell that telling failed.
  if (isTauri()) invoke("report_problem", { text }).catch(() => undefined);
}

/** What a failed command says to the player: the server's or the app's own words. */
export function toUiError(error: unknown): UiError {
  if (typeof error === "object" && error !== null && "message" in error) {
    return { message: String(error.message) };
  }
  return { message: typeof error === "string" ? error : "Something went wrong. Try again." };
}
