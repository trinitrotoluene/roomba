import type { SearchHost } from "../../../contract/interface/host";
import type { LookupView } from "../bindings/LookupView";
import {
  closeLookup,
  deletePlan,
  loadCatalogue,
  makePlan,
  openSitePage,
  pinPlan,
  read,
  reportProblem,
  setPlanFilter,
  setPlanTarget,
  toUiError,
  watchView,
} from "../ipc";
import { followLook } from "../shared/look";
import { followPlan } from "../shared/plan";
import type { Shown } from "../shared/screen";

/** Whatever went wrong, the player reads it. */
const says = (error: unknown): never => {
  throw new Error(toUiError(error).message);
};

/** What the search is given. It is there before the first view: until then the box counts as closed. */
export function createHost({ gaveUp, restart }: Shown): SearchHost {
  const openWatchers = new Set<(isOpen: boolean, plan?: string | null) => void>();
  const staminaWatchers = new Set<(stamina: LookupView["stamina"]) => void>();
  const doingWatchers = new Set<(doing: LookupView["doing"]) => void>();
  const madeWatchers = new Set<(made: LookupView["made"]) => void>();
  let last: LookupView | null = null;
  /** The one whose sign-in and items the screen has. */
  let screens: LookupView | null = null;

  const look = followLook();
  const plan = followPlan(() => last?.open ?? false);

  /** The screen may not have stopped watching, and would then stay in memory. */
  const startAnew = () => {
    for (const watchers of [openWatchers, look, staminaWatchers, doingWatchers, madeWatchers, plan])
      watchers.clear();
    restart();
  };
  const follow = (view: LookupView) => {
    const before = last;
    last = view;
    // First, so that nothing is drawn in another.
    look.set(view.look);
    if (before?.open && view.open && before.opening !== view.opening) {
      // It was closed for less than we heard of: what is there is from the opening before.
      for (const tell of openWatchers) tell(false);
    }
    // Another player must not see what was read for this one. Other items can wait until nobody looks.
    const isOthers = screens !== null && view.signIn !== screens.signIn;
    const hasOld = screens !== null && screens.items !== 0 && view.items !== screens.items;
    if (screens === null || isOthers || (hasOld && !view.open)) {
      const isFirst = screens === null;
      screens = view;
      if (!isFirst) startAnew();
    } else if (screens.items === 0) {
      // Its question is answered with these.
      screens = { ...screens, items: view.items };
    }
    if (before?.open !== view.open || before.opening !== view.opening) {
      for (const tell of openWatchers) tell(view.open, view.plan);
      plan.fetch();
    }
    for (const tell of staminaWatchers) tell(view.stamina);
    for (const tell of doingWatchers) tell(view.doing);
    for (const tell of madeWatchers) tell(view.made);
  };
  watchView("lookup", follow, (error) => gaveUp(error.message));

  return {
    watch(onOpen) {
      // Its own, as the same function may be given twice.
      const tell = (isOpen: boolean, plan?: string | null) => onOpen(isOpen, plan);
      openWatchers.add(tell);
      tell(last?.open ?? false, last?.plan);
      return () => void openWatchers.delete(tell);
    },
    watchLook: (onLook) => look.watch(onLook),
    watchStamina(onStamina) {
      const tell = (stamina: LookupView["stamina"]) => onStamina(stamina);
      staminaWatchers.add(tell);
      tell(last?.stamina ?? []);
      return () => void staminaWatchers.delete(tell);
    },
    watchDoing(onDoing) {
      const tell = (doing: LookupView["doing"]) => onDoing(doing);
      doingWatchers.add(tell);
      tell(last?.doing ?? null);
      return () => void doingWatchers.delete(tell);
    },
    watchPlan: (onPlan) => plan.watch(onPlan),
    pinPlan,
    setPlanFilter,
    watchMade(onMade) {
      const tell = (made: LookupView["made"]) => onMade(made);
      madeWatchers.add(tell);
      tell(last?.made ?? []);
      return () => void madeWatchers.delete(tell);
    },
    makePlan: (item, quantity) => makePlan(item, quantity).catch(says),
    setPlanTarget: (slug, item, quantity) => setPlanTarget(slug, item, quantity).catch(says),
    deletePlan: (slug) => deletePlan(slug).catch(says),
    close: () =>
      void closeLookup().catch((error: unknown) => reportProblem(toUiError(error).message)),
    catalogue: loadCatalogue,
    read,
    openPage: (kind, id) => openSitePage({ kind, id }),
    gaveUp,
  };
}
