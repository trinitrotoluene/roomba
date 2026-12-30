// The made-up players, market and gathering session that the fake API tells of.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { root } from "../lib.mjs";

const items = JSON.parse(await readFile(join(root, "scripts/fake-api/catalogue.json"), "utf8"));
const LETTERS = {
  basic: "D",
  common: "C",
  uncommon: "U",
  rare: "R",
  epic: "E",
  legendary: "L",
  mythic: "M",
};
const iconOf = (item) => `Items/${item.name}`;

export const catalogue = items.map((item, index) => ({
  id: item.key,
  name: item.name,
  tier: item.tier ?? -1,
  rarity: LETTERS[item.rarity] ?? "D",
  // Some with a bracket, one without a picture.
  iconAssetName: index === 0 ? "" : iconOf(item) + (index % 3 === 0 ? "[,3,10,500]" : ""),
  tag: "",
  hasCompendiumEntry: !item.unlisted,
  cannotListOnMarketplace: false,
}));

export const iconIndex = {
  icons: Object.fromEntries(items.slice(1).map((item, index) => [iconOf(item), `h${index}`])),
};

// Over 2^53, as the game's ids are.
export const PLAYERS = [
  {
    id: "9107199254740993001",
    name: "Wrenna",
    linked: [{ id: "9107199254740993002", name: "Miri" }],
  },
  { id: "9107199254740993003", name: "Tobin", linked: [] },
];
export const STRANGER = "9107199254740993999";
const ROPE = 5090004;
const INGOT = 5050001;
const PLANK = 6020003;

export const world = {
  nextPlayer: 0,
  session: null,
  /** What is gathered while none runs. */
  now: null,
  /** The accounts of the last start. */
  included: [],
  refuseStart: false,
  dropAnswer: false,
  fullOfPlans: false,
  slow: false,
  unpriced: false,
  loading: false,
  untrusted: false,
  untrustedReads: false,
  /** The name of one that the server refuses. */
  untrustedRead: null,
  down: false,
  refuseRefresh: false,
  slowRefresh: false,
  steady: false,
  /** How the next sign-in fails: "error", "spent" or "lost". */
  signInFails: null,
  /** Milliseconds before the code is answered. */
  signInTakes: 0,
  noCatalogue: false,
  manyOrders: false,
  alerts: [{ id: "a1", title: "An alert from before", body: "Told of long ago." }],
  /** By account: its stamina, if it isn't full. */
  drained: {},
  /** By account: when it starves, 0 once it does. Only of those that are hungry. */
  starvingAt: {},
  /** By account: "works", "rests", or "cycles" from one to the other. Else its stamina stays as it is. */
  does: {},
  /** When an account came to a tenth, and whether that was told. */
  emptyAt: {},
  /** Those that have lost enough for "full" to be news. */
  tired: new Set(),
  /** Logged off. */
  away: new Set(),
  /** Left out of the session. */
  outside: new Set(),
  /** By account: its last skill and craft, as the message has them, and each skill's XP. */
  progress: {},
  /** By account: what makes the steps of its craft. */
  crafts: {},
  isPaused: false,
  /** What each skill begins with. */
  xpBefore: 0,
  /** As servers before it was sent. */
  noPlace: false,
  noLive: false,
};

/** `keep`: with what is gathered without one. False if there is nothing. */
export function startSession(keep = false) {
  const { now } = world;
  world.now = null;
  const id = `00000000-0000-4000-8000-${String(Date.now()).slice(-12)}`;
  if (keep && now) {
    world.session = { ...now, id };
    return true;
  }
  world.session = {
    id,
    startedAt: Date.now(),
    quantities: { [ROPE]: 120, [INGOT]: 40 },
  };
  return false;
}

export function gain(item = ROPE, quantity = 12) {
  const gathers = world.session ?? world.now;
  if (!gathers) return;
  const { quantities } = gathers;
  quantities[item] = (quantities[item] ?? 0) + quantity;
}

/** Gathers without a session. It begins with the first. */
export function gatherNow() {
  world.now ??= { startedAt: Date.now(), quantities: {} };
  gain();
}

export function report(session = world.session) {
  if (!session) return null;
  const elapsedSeconds = Math.floor((Date.now() - session.startedAt) / 1000);
  const prices = { [ROPE]: 41, [INGOT]: 9.5 };
  const list = Object.entries(session.quantities).map(([itemId, quantity]) => ({
    itemId: Number(itemId),
    isCargo: false,
    quantity,
    worth: world.unpriced ? null : quantity * (prices[itemId] ?? 6),
  }));
  const worth = list.reduce((sum, item) => sum + (item.worth ?? 0), 0);
  return {
    id: session.id,
    startedAt: new Date(session.startedAt).toISOString(),
    endedAt: null,
    settling: false,
    elapsedSeconds,
    trackedSeconds: elapsedSeconds,
    worth,
    hourly: elapsedSeconds < 300 || world.unpriced ? null : (worth * 3600) / elapsedSeconds,
    items: list,
  };
}

export function sellOrders() {
  if (!world.manyOrders) return [ROPE, INGOT];
  return Array.from({ length: 400 }, (_, index) => 7_000_000 + index);
}

export function buyOrders() {
  if (!world.manyOrders) return [PLANK];
  return Array.from({ length: 200 }, (_, index) => 8_000_000 + index);
}
