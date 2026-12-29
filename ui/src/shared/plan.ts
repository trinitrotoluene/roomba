import type { PinnedPlan } from "../../../contract/interface/view";
import type { PlanView } from "../bindings/PlanView";
import { getPlan, reportProblem, toUiError, watchPlanView } from "../ipc";

type OnPlan = (plan: PinnedPlan | null) => void;

/** The pinned plan as the screens want it. Its figures are large, so they are fetched only once they are others, and wanted. */
export function followPlan(isWanted: () => boolean) {
  const watchers = new Set<OnPlan>();
  let last: PinnedPlan | null | undefined;
  let view: PlanView | null = null;
  /** The number of the figures that `last` has. */
  let has: number | null = null;
  let isAsking = false;

  const tell = (plan: PinnedPlan | null) => {
    last = plan;
    for (const onPlan of watchers) onPlan(plan);
  };
  const failed = (error: unknown) => reportProblem(toUiError(error).message);

  const fetch = () => {
    if (!view || has === view.figures || isAsking || !isWanted()) return;
    isAsking = true;
    getPlan()
      .then((whole) => {
        isAsking = false;
        // Something else may be pinned by now, and is asked for below.
        if (whole && view?.slug === whole.slug) {
          const { figures, ...plan } = whole;
          has = figures;
          tell({ ...plan, ...told(view) });
        }
        // Without an answer to this one there is none to the next either.
        if (whole) fetch();
      })
      .catch((error: unknown) => {
        isAsking = false;
        failed(error);
      });
  };

  watchPlanView((now) => {
    const old = view?.slug === now?.slug ? last : null;
    view = now;
    if (!now) {
      has = null;
      tell(null);
      return;
    }
    if (!old) has = null;
    // What was gathered since belongs to figures that aren't here yet: with the old ones it would be too little.
    if (!old) tell({ ...NOTHING, ...told(now), state: now.state === "ok" ? "loading" : now.state });
    else if (has === now.figures) tell({ ...old, ...told(now) });
    fetch();
  }, failed);

  return {
    watch(onPlan: OnPlan) {
      // Its own, as the same function may be given twice.
      const tellPlan: OnPlan = (plan) => onPlan(plan);
      watchers.add(tellPlan);
      if (last !== undefined) tellPlan(last);
      return () => void watchers.delete(tellPlan);
    },
    /** Nobody who watches so far does any more. */
    clear: () => watchers.clear(),
    /** They may be wanted now. */
    fetch,
  };
}

const NOTHING = { saved: null, costing: null, scratch: null, items: [] };

function told({ slug, skills, tiers, state, readAt, counts }: PlanView) {
  return { slug, skills, tiers, state, readAt, counts };
}
