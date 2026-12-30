// The saved craft plans of the made-up player. They begin as `reads/SavedCraftPlan.json` has them.
import { answer } from "./reads.mjs";

const { mySavedCraftPlans } = await answer("MySavedCraftPlans", {});
const { savedCraftPlan } = await answer("SavedCraftPlan", {});
const isOwn = ({ slug }) => mySavedCraftPlans.some((plan) => plan.slug === slug);
/** The player's own are changed. The others stay as they are. */
const all = savedCraftPlan.map((plan) => ({ ...plan, isOwn: isOwn(plan) }));

const refused = (message, code) => {
  throw new Error(code ?? "", { cause: message });
};
const own = (slug) =>
  all.find((plan) => plan.isOwn && plan.slug === slug) ??
  refused("This saved plan doesn't exist: it may have been deleted.");
/** As the server gives it back: with every field. */
const planOf = ({ targets, region, choices, sourcing, hourValue }) => ({
  targets: targets.map((target) => ({ attempts: null, ...target })),
  region: region ?? null,
  choices: choices ?? [],
  sourcing: sourcing ?? "AUTO",
  hourValue: hourValue ?? null,
});
const now = () => new Date().toISOString();

export const READS = {
  MySavedCraftPlans: () => ({
    mySavedCraftPlans: all
      .filter((plan) => plan.isOwn)
      .map(({ slug, name, updatedAt, plan }) => ({ slug, name, updatedAt, targets: plan.targets })),
  }),
  SavedCraftPlan: ({ slug }) => ({
    savedCraftPlan: all.find((plan) => plan.slug === slug) ?? null,
  }),
};

let last = 0;
export function create({ name, plan, countHeld }, isFull) {
  if (isFull)
    refused("You have 50 saved plans, the most there can be: delete one to save another.");
  last += 1;
  const slug = `Made${String(last).padStart(6, "0")}`;
  const made = {
    ...all[0],
    ...{ slug, name, countHeld, plan: planOf(plan) },
    ...{ role: "OWNER", updatedAt: now(), revision: 1, isOwn: true },
  };
  all.unshift(made);
  return { createSavedCraftPlan: { plan: made, notice: null } };
}

export function update(slug, { plan }, baseRevision) {
  const saved = own(slug);
  if (baseRevision !== saved.revision) {
    refused("This plan was changed since you opened it.", "PLAN_CHANGED");
  }
  Object.assign(saved, { plan: planOf(plan), updatedAt: now(), revision: saved.revision + 1 });
  return { updateSavedCraftPlan: saved };
}

export function remove(slug) {
  all.splice(all.indexOf(own(slug)), 1);
  return { deleteSavedCraftPlan: true };
}
