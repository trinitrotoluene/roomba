// What the screens may ask of the program. Each is a module whose one export is `mount`, and its styles: `overlay.js` and
// `overlay.css`, `search.js` and `search.css`. The site serves them (crates/core/src/screens). contract.json has what they can
// count on: this file's number, the queries that the program sends for them, and the themes that its settings offer.
import type {
  CardLink,
  Corner,
  DoingView,
  OverlayView,
  PartChoice,
  PinnedPlan,
  PlanFilter,
  StaminaView,
} from "./view";

export interface Host {
  /** Calls back with the view now and at each change, until the returned function is called. The first has the stored notices. */
  watch(onView: (view: OverlayView) => void): () => void;
  /** Ask only. How it goes is in the view. */
  startSession(): void;
  /**
   * Starts one with what `gathering` has without a session. Its first reading then has the same `clockZeroMs`. Missing from an
   * older program: a session begins from zero.
   */
  keepGathering?(): void;
  endSession(): void;
  /** `atMs` as the page saw it: a notice with a newer one stays. */
  dismiss(seen: { id: string; atMs: number }[]): void;
  /** Rejects if the browser couldn't be opened. */
  openLink(link: CardLink): Promise<void>;
  /** Opens the program's settings, and ends F8. Missing from an older program: then there is no button for it. */
  openSettings?(): void;
  /**
   * Calls back with how the player wants it to look now and at each change, until the returned function is called. Missing from
   * an older program: then it looks as ever.
   */
  watchLook?(onLook: (look: LookView) => void): () => void;
  /** As `SearchHost.watchPlan` and `pinPlan`. Missing from an older program, as is the next: then there are no plans. */
  watchPlan?(onPlan: (plan: PinnedPlan | null) => void): () => void;
  pinPlan?(slug: string | null): Promise<void>;
  /** Opens the search at the pinned plan's card, and ends F8. */
  openPlan?(): void;
  reportProblem(text: string): void;
  /** The pack can't go on: the page shows its own line. */
  gaveUp(text: string): void;
}

/** As saved: the program checks its form, and the screen what it means. How large all is, is the program's alone. */
export interface LookView {
  /** An id in contract.json. The screen's first theme stands in for one it doesn't know. */
  theme: string;
  /** How see-through the panels are, in percent, from 0 to 100. More than the theme allows: as the theme comes. */
  clear: number;
}

/**
 * What a program offers that lets the player move the overlay, by F8. Its window is always as large as the game, and the
 * overlay lies and moves within it. F8 changes neither its size nor its place, so that nothing can flicker.
 */
export interface MoveHost extends Host {
  /** Calls back with the settings now and at each change, until the returned function is called. */
  watchMove(onMove: (move: MoveView) => void): () => void;
  /** The keys that are the overlay's while it takes them, as `interact` says. Each press once, and its release. */
  watchKeys(onKey: (key: MoveKey, isDown: boolean, isFine?: boolean) => void): () => void;
  /** Shift with an arrow is told too, as `isFine`. Missing from an older program: then the game has it. */
  readonly hasFineKeys?: boolean;
  savePlace(place: Place): void;
  /**
   * Where the mouse is the overlay's. At each change, as the root gets another size, and at least every 250 ms while
   * `interact` says so: after 1.5 seconds without a word the mouse is the game's again.
   */
  setArea(area: Area): void;
  /**
   * The player has put the panel's parts in this order, some of them off: save it, for `OverlayView.parts`. None: as nothing was
   * changed. Missing from an older program, as is the next: then nothing can be arranged.
   */
  saveParts?(parts: PartChoice[] | null): void;
  /** The parts there are, in their own order, for the program's settings, which list those they have a name for. Told once, at the start. */
  setParts?(parts: PartInfo[]): void;
  /** Esc: as F8 does. */
  leave(): void;
}

/** What a part is called, and whether it is on by itself. */
export interface PartInfo extends PartChoice {
  name: string;
}

/** In CSS pixels of the root. */
export interface Area {
  /** The root's size that this is about. */
  wide: number;
  high: number;
  /** What is drawn that the mouse can use, all of it within the root, at most 64. None while the overlay is on its way. */
  rects: { x: number; y: number; wide: number; high: number }[];
  /** A button that was pressed on it is still down: until then the mouse is the overlay's everywhere. */
  held: boolean;
}

export interface MoveView {
  place: Place;
  movement: Movement;
}

/** What is saved. */
export interface Place {
  corner: Corner;
  /** How far from that corner, in CSS pixels: 0 and 0 in it. */
  x: number;
  y: number;
  /** How wide the panel is, in CSS pixels. Null: as by itself. Missing from an older program: then it can't be changed. */
  wide?: number | null;
  /** How high the panel may grow, in CSS pixels. Null: as by itself. Missing from an older program: then it can't be changed. */
  high?: number | null;
}

export type Movement = "calm" | "fluid";

export type MoveKey = "left" | "right" | "up" | "down" | "enter" | "esc";

/**
 * The pack's one export. Returns what removes it. The root has a size of its own: at least 280px wide, and high
 * enough for the panel, the bell and a notification of 136px (480px always is). The host is a `MoveHost` if it has
 * `watchMove`, and the root is then as large as the game.
 */
export type Mount = (root: HTMLElement, host: Host) => () => void;

/** What the search over the game needs of the program. */
export interface SearchHost {
  /**
   * Calls back whether the box is open now and at each change, until the returned function is called. Once open, the
   * window has the keyboard. The page goes on from where it was left, but with `plan`, a slug: then with that plan's card.
   */
  watch(onOpen: (isOpen: boolean, plan?: string | null) => void): () => void;
  close(): void;
  /** Every item, the hidden ones too. Asked for once, before the box first opens. Rejects as `read`. */
  catalogue(): Promise<CatalogueItem[]>;
  /** Asks the site one of the program's reads (contract.json), and gives back its `data`. Rejects with a `ReadFailure`. */
  read(name: string, variables: Record<string, unknown>): Promise<unknown>;
  /** The stamina of the characters in the game, as the overlay has it: now and at each change. Empty without one. */
  watchStamina(onStamina: (accounts: StaminaView[]) => void): () => void;
  /**
   * What the player's characters do and what goes on by itself, as the overlay has it: now and at each change while the search is
   * open, and null while it isn't. Missing from an older program.
   */
  watchDoing?(onDoing: (doing: DoingView | null) => void): () => void;
  /** As `Host.watchLook`. */
  watchLook?(onLook: (look: LookView) => void): () => void;
  /**
   * Calls back with the pinned plan now and at each change, until the returned function is called: the program keeps it for the
   * signed-in player, and reads it again by itself. Missing from an older program: then nothing can be pinned.
   */
  watchPlan?(onPlan: (plan: PinnedPlan | null) => void): () => void;
  /** Pins it in place of any other, without a filter; null unpins. Rejects if it couldn't be saved. */
  pinPlan?(slug: string | null): Promise<void>;
  /** Of the pinned plan. Rejects without one. */
  setPlanFilter?(filter: PlanFilter): Promise<void>;
  /**
   * Calls back with the slugs of the craft plans that the signed-in player made here, now and at each change. No other plan can be
   * changed or deleted. Missing from an older program, as are the three below it. They reject with an error whose `message` is for
   * the player, and one is done at a time.
   */
  watchMade?(onMade: (slugs: string[]) => void): () => void;
  /**
   * Makes a craft plan of so many of an item in all, a whole number of 1 to 1,000,000. The plan has the item's name and makes
   * everything itself. It is pinned at once, in place of any other. Returns its slug.
   */
  makePlan?(item: string, quantity: number): Promise<string>;
  /** So many of an item in a plan of `watchMade`: beside its other targets, or in place of what it had of that item. */
  setPlanTarget?(slug: string, item: string, quantity: number): Promise<void>;
  /** Deletes a plan of `watchMade`, and unpins it. */
  deletePlan?(slug: string): Promise<void>;
  /** Opens the site in the browser: the program makes the address. Rejects if it couldn't. */
  openPage(kind: PageKind, id: string): Promise<void>;
  /** The pack can't go on. */
  gaveUp(text: string): void;
}

/** One of `GetSearchCatalogue`. */
export interface CatalogueItem {
  /** `123`, or `cargo:123`. */
  id: string;
  name: string;
  /** Under 1: none. */
  tier: number;
  /** As the API has it: its name or its first letter. */
  rarity: string;
  /** The address of its picture. */
  icon: string | null;
  hasCompendiumEntry: boolean;
  cannotListOnMarketplace: boolean;
}

export type ReadFailure =
  | "signedOut"
  /** Too many at once, or in a minute. */
  | "busy"
  /** The server's no. */
  | "refused"
  | "outOfDate"
  | "unreachable";

/** Each with what its id is. */
export type PageKind =
  /** As the catalogue's: `123`, or `cargo:123`. */
  | "item"
  /** An entity id. */
  | "player"
  | "claim"
  /** A slug. */
  | "store"
  | "plan"
  /** An order's id, whose book opens. */
  | "sellOrder"
  | "buyOrder"
  /** The text looked for. */
  | "search"
  /** These have none: an empty one. */
  | "orders"
  | "plans"
  | "gathering";

/** The search's one export. Its root is 480 by 420. */
export type MountSearch = (root: HTMLElement, host: SearchHost) => () => void;
