// How the made-up plan stands as things are gathered, crafted and collected. It begins as `reads/CraftPlan.json` has it.
import { answer } from "./reads.mjs";

const { craftPlan } = await answer("CraftPlan", {});
const LOG = "6010001";
const BOARD = "6020031";
const SAP = "6110022";
/** What a craft of so many boards takes: a log each. */
const BATCH = 20;

const { rows } = craftPlan.average;
const by = (value) => Object.fromEntries(rows.map((row) => [row.item, value(row)]));
const held = by((row) => row.fromInventory);
const inCrafts = by(() => 0);
const growing = by(() => 0);

export const plan = { revision: 3, gone: false };

/** Its rows are in order: what is made comes before what it takes. */
export function counts() {
  const toGo = {};
  return rows.map(({ item, needed: first, step }) => {
    let needed = first;
    for (const parent of rows) {
      const takes = parent.step?.needs.find((it) => it.item === item)?.quantity;
      if (takes) needed -= takes * (parent.needed - parent.fromInventory - toGo[parent.item]);
    }
    needed = Math.max(0, needed);
    const covered = Math.min(needed, held[item]);
    toGo[item] = needed - covered;
    const toMake = step ? toGo[item] : 0;
    const has = { held: held[item], inCrafts: inCrafts[item], growing: growing[item] };
    return { item, needed, covered, toMake, ...has };
  });
}

/** The costing, as it stands now. */
export function costing() {
  const now = Object.fromEntries(counts().map((it) => [it.item, it]));
  const average = {
    ...craftPlan.average,
    rows: rows.map((row) => ({
      ...row,
      needed: now[row.item].needed,
      fromInventory: now[row.item].covered,
    })),
  };
  return { craftPlan: { ...craftPlan, average, typical: null, unlucky: null } };
}

export function gather() {
  held[SAP] += 45;
}

export function begin(boards = BATCH) {
  held[LOG] -= boards;
  held[BOARD] += boards;
  inCrafts[BOARD] += boards;
}

export function collect(boards = BATCH) {
  inCrafts[BOARD] -= boards;
}

export function cancel(boards) {
  held[LOG] += boards;
  held[BOARD] -= boards;
  inCrafts[BOARD] -= boards;
}

export function buy() {
  held[SAP] += 90;
}

// --- Passive crafts: one building with two slots, and each craft gives 10 boards in 10 seconds. ---

const GIVES = 10;
const LASTS = 10_000;
const SLOTS = 2;
const batch = { queued: 0, ends: [], done: 0, doneAt: undefined };

export function place(crafts = 5) {
  batch.queued += crafts;
  begin(crafts * GIVES);
  work();
}

/** Returns whether anything changed. */
export function work() {
  const grew = grow();
  const over = batch.ends.filter((at) => at <= Date.now());
  batch.ends = batch.ends.filter((at) => at > Date.now());
  if (over.length > 0) batch.doneAt = Math.max(...over);
  batch.done += over.length;
  const free = Math.min(SLOTS - batch.ends.length, batch.queued);
  for (let count = 0; count < free; count++) batch.ends.push(Date.now() + LASTS);
  batch.queued -= free;
  return over.length + free > 0 || grew;
}

export function collectPassive() {
  collect(batch.done * GIVES);
  Object.assign(batch, { done: 0, doneAt: undefined });
}

export function cancelPassive() {
  cancel((batch.queued + batch.ends.length) * GIVES);
  Object.assign(batch, { queued: 0, ends: [] });
}

export function passive(player) {
  const running = batch.ends.length;
  if (batch.queued + running + batch.done === 0) return [];
  const rounds = Math.ceil(batch.queued / SLOTS);
  return [
    {
      id: player.id,
      place: 0,
      buildingId: "8007199254740993001",
      buildingName: "Fine Carpentry Station",
      recipeId: 602,
      itemId: Number(BOARD),
      quantity: GIVES,
      queued: batch.queued,
      running,
      done: batch.done,
      nextAt: running > 0 ? Math.min(...batch.ends) : undefined,
      lastAt: running > 0 ? Math.max(...batch.ends) + rounds * LASTS : undefined,
      doneAt: batch.doneAt,
    },
  ];
}

// --- What grows: four plants, each of 10 mushrooms. They grow 10 seconds, want water, grow again, and are ready. ---

const WATER_BUCKET = 11007;
const PLANTS = 4;
/** `thirsty` ones want water as their time is over. */
const crop = { ends: [], thirsty: true, waiting: 0, ready: 0 };

function grows(plants) {
  // Two at a time.
  for (let count = 0; count < plants; count++)
    crop.ends.push(Date.now() + LASTS + (count % 2) * 3000);
}

function hold(plants) {
  for (const its of [held, inCrafts, growing]) its[SAP] += plants * GIVES;
}

export function plant() {
  if (crop.ends.length + crop.waiting + crop.ready > 0) return;
  crop.thirsty = true;
  hold(PLANTS);
  grows(PLANTS);
}

export function water() {
  if (crop.ends.length > 0) return;
  crop.thirsty = false;
  grows(crop.waiting);
  crop.waiting = 0;
}

function grow() {
  const left = crop.ends.filter((at) => at > Date.now());
  const over = crop.ends.length - left.length;
  crop.ends = left;
  crop[crop.thirsty ? "waiting" : "ready"] += over;
  return over > 0;
}

/** At most so many: they are in the bag then. */
export function harvest(plants = PLANTS) {
  const its = Math.min(plants, crop.ready);
  crop.ready -= its;
  hold(-its);
  held[SAP] += its * GIVES;
}

export function placed(player) {
  const { ends, waiting, ready } = crop;
  if (ends.length + waiting + ready === 0) return [];
  return [
    {
      id: player.id,
      place: 0,
      placedId: 84041585,
      itemId: Number(SAP),
      growing: ends.length,
      waiting,
      ready,
      needsItemId: waiting > 0 ? WATER_BUCKET : undefined,
      nextAt: ends.length > 0 ? Math.min(...ends) : undefined,
      lastAt: ends.length > 0 ? Math.max(...ends) : undefined,
    },
  ];
}
