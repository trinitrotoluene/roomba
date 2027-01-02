// What the program tells the overlay's screen. All times are Unix milliseconds.

export interface OverlayView {
  /** The player can see the overlay: the page must not judge that by itself. */
  visible: boolean;
  /**
   * The player hid it: only notifications come out, and go again. With `visible` false not even those, and what comes
   * meanwhile is for the bell. Missing from an older program.
   */
  hidden?: boolean;
  /** The overlay takes the mouse. */
  interact: boolean;
  corner: Corner;
  /** One line in place of the figures. */
  notice: Notice | null;
  session: SessionView;
  /**
   * What gathering gave in the running session, or gives while none runs, with `noSession`. None: nothing is gathered, or none was
   * read yet. An older program or server has none while no session runs.
   */
  gathering: GatheringView | null;
  /**
   * Those of the player's characters that crafted or gained XP in the running session, or since the gathering without one began.
   * Else those that craft, until some minutes after their last step: an older program or server has none then. Empty if the server
   * doesn't tell. Missing from an older program.
   */
  crafting?: CrafterView[];
  /**
   * The passive crafts of the player's characters, with a session or without one, by `place`. Empty while there are none, or
   * the server doesn't tell. Missing from an older program.
   */
  passive?: PassiveView[];
  /** What the player's characters have placed, as `passive`. Missing from an older program. */
  growing?: GrowingView[];
  /** With a session or without one. None: no character is in the game. */
  stamina: StaminaListView | null;
  /** Newest first, at most 20. */
  notices: NoticeView[];
  /** The panel's parts as the player has them, in order. None, or missing from an older program: nothing was changed yet. */
  parts?: PartChoice[] | null;
  /** Settings has something new: its button has a mark. */
  news: boolean;
  /** The key that lets the mouse use the overlay, as the player reads it: `F8`. */
  interactKeys: string;
}

/** One part of the panel, by an id that only the screen understands. */
export interface PartChoice {
  id: string;
  on: boolean;
}

export type Corner = "topLeft" | "topRight" | "bottomLeft" | "bottomRight";

export type Notice =
  | { kind: "signedOut" }
  /** The site no longer takes what this version asks: it shows nothing until it is updated. */
  | { kind: "outOfDate"; way: WayOut }
  | { kind: "offline"; sinceMs: number };

export type WayOut =
  /** It can't update itself. */
  | "none"
  /** Settings has the button. */
  | "settings"
  /** The player has clicked it. */
  | "underWay";

export interface SessionView {
  state: SessionState;
  failure: SessionFailure | null;
}

export type SessionState =
  | "unknown"
  | "idle"
  | "starting"
  | "running"
  | "ending";

export interface SessionFailure {
  /** Else it was a start. */
  ending: boolean;
  atMs: number;
  reason: FailureReason;
}

export type FailureReason =
  /** The server's own words, for the player. */
  | { kind: "refused"; text: string }
  | { kind: "noAccounts" }
  | { kind: "outOfDate" }
  | { kind: "unreachable" }
  /** Whether it happened isn't known. */
  | { kind: "unsure" }
  /** The session did start, but from zero: there was nothing to keep. Never from an older program. */
  | { kind: "nothingKept" };

export interface NoticeView {
  id: string;
  /** Raised, or last added to. */
  atMs: number;
  kind: CardKind;
  /** The account's name, for stamina, and for a trade of another account than the signed-in one. */
  account: string | null;
  /** That account's, for stamina and passive crafts: see `StaminaView`. */
  place: number | null;
  /** Where passive crafts are done. Missing from an older program. */
  building?: string | null;
  /** For the kind "passiveDone": things that grew are ready, not crafts done. Missing from an older program. */
  grown?: boolean;
  item: ItemView | null;
  quantity: number | null;
  coins: number | null;
  region: string | null;
  /** The site's own words, for the kind "site" alone. */
  title: string | null;
  body: string | null;
  link: CardLink | null;
}

export type CardKind =
  | "staminaFull"
  | "staminaOut"
  /** A character has little satiation left: `account` and `place`, as for stamina. */
  | "hungry"
  /** It has none, and loses health. */
  | "starving"
  | "sold"
  | "bought"
  /** There is enough of a gathered item for the pinned plan: `item`, and `quantity` as much as it needs. */
  | "planEnough"
  /** The same, as the last craft of it is finished. */
  | "planCrafted"
  /**
   * All of an account's passive crafts at a building are done and wait there: `account`, `place` and `building`. If all give
   * the same, that is `item`, and `quantity` how much; else `item` is null, and `quantity` how many crafts. With `grown`: all of
   * a kind that an account has placed are ready. `item` is what they mainly give, `quantity` how many of them there are, and
   * `building` is null. Those of several buildings or accounts
   * can be in one: `building` and `place` are then null, `account` has all the names, and `quantity` can change while `atMs` stays.
   */
  | "passiveDone"
  | "site";

export type CardLink = "orders" | "notifications";

/** The figures of a session of gathering, or of gathering without one. */
export interface GatheringView {
  /**
   * None runs: it comes and goes by itself, and nothing of it is kept. As a session starts it can still be there for a moment.
   * Missing from an older program, which has only a session's.
   */
  noSession?: boolean;
  /** The clock shows the time since then. */
  clockZeroMs: number;
  /** At its longest: 12 hours. */
  clockStopped: boolean;
  /** None: there are items, and none has a price. */
  worth: number | null;
  /** None: too early to say, or `worth` is none. Without a session it is the pace of late. */
  hourly: number | null;
  /** What anything an hour is over: the session's time without what wasn't tracked. Under 300 it is too early to say. */
  trackedSeconds: number;
  /** In any order: those gained in the last minute, and the two most gathered of the others. */
  items: GatheredView[];
  /** In the same way what monsters gave, in none of the figures above. Missing from an older program. */
  loot?: GatheredView[];
  readAtMs: number;
  /** Its figures are old: it says when they were read. */
  stale: boolean;
}

export interface GatheredView {
  item: ItemView;
  /** In the session. */
  total: number;
  /** None: no reading showed a gain yet. */
  lastGain: GainView | null;
}

export interface GainView {
  /** Adds up, until a reading showed no more and a minute has passed since the last. At most the total. */
  quantity: number;
  /** The last of them. */
  atMs: number;
}

/** What a character did in the session, but for what it gathered. While nothing is gathered only its craft, and never its `skill`. */
export interface CrafterView {
  id: string;
  name: string;
  /** As in `StaminaView`. */
  place: number | null;
  /** The one that gained XP last. None: none did yet. */
  skill: SkillView | null;
  /** None: it crafted nothing yet. */
  craft: CraftView | null;
}

export interface SkillView {
  /** The game's. */
  id: number;
  name: string;
  /** In the session, or since the gathering without one began. */
  xp: number;
  /** Lately. None: too early to say. */
  hourly: number | null;
  /** When it last gained. */
  atMs: number;
}

/** The craft that a character works on. A finished one stays until the first step of the next. */
export interface CraftView {
  id: string;
  item: ItemView;
  /** What all of it gives. */
  quantity: number;
  /** Of the whole craft, whoever worked on it. */
  progress: number;
  total: number;
  /** At the character's own pace. None: too early to say. */
  secondsLeft: number | null;
  /** Whose it is, if somebody else's. */
  owner: string | null;
  /** The character's own last step. */
  stepAtMs: number;
  finishedAtMs: number | null;
  /** None: it gives none, nobody knows, or the player doesn't want to see it. Missing from an older program. */
  xp?: CraftXpView | null;
}

/** What the character gains if it does all the rest: an estimate. */
export interface CraftXpView {
  /** 0 once the craft is finished: there was some. */
  left: number;
  /** The skill's level now and then, if that brings a new one. */
  level: number | null;
  levelAfter: number | null;
  /** Else the part it is of the present one: 0.18 for 18%. None at the last level. */
  levelPart: number | null;
}

/** Passive crafts of one recipe that a character has at one building. */
export interface PassiveView {
  /** The character's. */
  id: string;
  name: string;
  /** As in `StaminaView`. */
  place: number | null;
  building: { id: string; name: string };
  /** The game's. */
  recipe: number;
  /** Its main output. */
  item: ItemView;
  /** What one craft gives. */
  quantity: number;
  /** How many crafts wait for a slot, are under way, and are done but not collected. */
  queued: number;
  running: number;
  done: number;
  /** When the next one will be done, and the last. None: not known, or nothing is queued or running. It may be over already. */
  nextAtMs: number | null;
  lastAtMs: number | null;
  /** When the newest of those done was. */
  doneAtMs: number | null;
}

/** Things of one kind that a character has placed: crops, traps, collectors. */
export interface GrowingView {
  /** The character's. */
  id: string;
  name: string;
  /** As in `StaminaView`. */
  place: number | null;
  /** The kind: the game's id of what was placed. */
  placed: number;
  /** What it mainly gives. */
  item: ItemView;
  /** How many of them grow, wait for something, and are ready: things, not items. */
  growing: number;
  waiting: number;
  ready: number;
  /** What most of the waiting ones need, when that is known. With an older server: what all of them need, when it is one thing. */
  needs: ItemView | null;
  /**
   * How many of the waiting ones need what, in a steady order, not by count. Those of which it isn't known are in `waiting`
   * alone. Empty if the server doesn't tell. Missing from an older program.
   */
  needsEach?: GrowingNeedView[];
  /** When the next one's growth ends, and the last's. None: not known, or none grows. It may be over already. */
  nextAtMs: number | null;
  lastAtMs: number | null;
  /** When we first saw all of them ready, by this PC's clock. None: they aren't. */
  readySinceMs: number | null;
}

/** What goes on: each as in `OverlayView`. */
export interface DoingView {
  gathering: GatheringView | null;
  crafting: CrafterView[];
  passive: PassiveView[];
  growing: GrowingView[];
}

/** So many things need an item before they go on. */
export interface GrowingNeedView {
  item: ItemView;
  count: number;
}

/** The stamina of the player's characters that are in the game. */
export interface StaminaListView {
  /**
   * At most 6, those in the session first. One who joins comes last. One who logs off from a session stays, unless one that is
   * here needs the row; without one its row goes.
   */
  characters: StaminaView[];
  /** Those left out of `characters`. */
  more: number;
  /** Reason enough to show it when nothing else is: somebody isn't full. It changes slowly, so that nothing flickers. */
  worthShowing: boolean;
  /** The figures are old: since when. */
  staleSinceMs: number | null;
}

export interface StaminaView {
  id: string;
  name: string;
  /** Among the player's accounts, from 0: its colour goes by it. None: the server doesn't say. */
  place: number | null;
  inSession: boolean;
  now: number;
  max: number;
  state: StaminaState;
  /** It is hungry: when it starves, and 0 once it does. None: it is fed, or that isn't known. Missing from an older program. */
  starvingAtMs?: number | null;
}

export type StaminaState =
  | { kind: "full" }
  | { kind: "out" }
  | { kind: "draining"; emptyAtMs: number }
  | { kind: "idle" }
  /** Logged off, for now: its figures are old. */
  | { kind: "offline" };

export interface ItemView {
  /** `123`, or `cargo:123`. */
  key: string;
  name: string;
  /** 1 to 10. */
  tier: number | null;
  rarity: Rarity;
  cargo: boolean;
  /** The address of its picture. */
  icon: string | null;
}

export type Rarity =
  | "basic"
  | "common"
  | "uncommon"
  | "rare"
  | "epic"
  | "legendary"
  | "mythic";

/** Which of a plan's steps are suggested. An empty list: all of them. */
export interface PlanFilter {
  /** The game's ids. */
  skills: readonly number[];
  /** Of the items, 0 for those that have none. */
  tiers: readonly number[];
}

/** The craft plan the player has pinned. `plan/planView.ts` reckons what is shown of it. */
export interface PinnedPlan extends PlanFilter {
  slug: string;
  /**
   * `failed`: it couldn't be read just now, and what there is, is what was last read. `gone`: deleted, or no longer shared.
   */
  state: "loading" | "ok" | "failed" | "gone";
  /** When the two below were read. None: they weren't yet. */
  readAt: number | null;
  /** `savedCraftPlan` and `craftPlan`, as the site's documents of these names have them: `planView` knows their types. Of
   * the three views of a costing, `scratch` too, the program may leave only the one for the plan's luck, under `average`.
   */
  saved: unknown;
  costing: unknown;
  /**
   * `craftPlan` of the same plan with nothing held, which completion is measured against. None: it wasn't read yet, or not for
   * the plan as it is now. It is read again only as the plan itself changes.
   */
  scratch?: unknown;
  /** What `costing` names, as an item always shows. */
  items: readonly ItemView[];
  /**
   * How the plan's items stand this second, by key (as `costing`'s rows have it). Newer than `costing`, whose figures they
   * replace. None: the server doesn't tell, and `costing` is all there is. Missing from an older program.
   */
  counts?: Readonly<Record<string, PlanCount>> | null;
}

/**
 * One item of the pinned plan. To go is `needed - covered`. `needed` is 0 for what the plan needs no more now, of which nothing is
 * to go, and for a target of attempts: only that is as `costing` has it. All may be fractions.
 */
export interface PlanCount {
  needed: number;
  /** Held, left over from other steps, or owned. */
  covered: number;
  /** Of what is to go, what is made or unpacked. The rest is bought. */
  toMake: number;
  /** In all the places the plan counts, `inCrafts` included. */
  held: number;
  /** In crafts that weren't collected yet, `growing` included. */
  inCrafts: number;
  /** Of `inCrafts`, what grows or can be harvested. 0 if the server doesn't tell. Missing from an older program. */
  growing?: number;
}
