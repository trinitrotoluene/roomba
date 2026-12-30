import type { Area, MoveHost, MoveKey, MoveView } from "../../../contract/interface/host";
import type { OverlayView } from "../bindings/OverlayView";
import {
  dismissNotices,
  endSession,
  leaveOverlay,
  listenToKeys,
  openLink,
  openPlan,
  openSettings,
  pinPlan,
  reportArea,
  reportProblem,
  saveParts,
  savePlace,
  startSession,
  tellParts,
  tellSounds,
  toUiError,
  watchView,
} from "../ipc";
import { followLook } from "../shared/look";
import { followPlan } from "../shared/plan";
import { play } from "../shared/sound";

const report = (error: unknown) => reportProblem(toUiError(error).message);

/** What a screen is given. It is there before the first view, and `watch` calls back once one came. */
export function createHost(giveUp: (text: string) => void): MoveHost {
  const watchers = new Set<(view: OverlayView) => void>();
  const keys = new Set<(key: MoveKey, isDown: boolean, isFine: boolean) => void>();
  let last: OverlayView | null = null;
  let area: Area | null = null;
  let isOver = false;
  /** How the last sound went, as the program knows it. The site plays in place of one that can't be heard. */
  let sounds: boolean | null = null;

  /** Without a word for a while, the program takes the mouse back. */
  const tell = () => {
    if (area && !isOver) void reportArea(area).catch(report);
  };
  const ring = async (sound: OverlayView["sound"]) => {
    let now: boolean | null = null;
    try {
      if (await play(sound)) now = true;
    } catch (error) {
      now = false;
      report(error);
    }
    if (now === null || now === sounds) return;
    await tellSounds(now);
    // Only now: if it couldn't be told, the next sound does.
    sounds = now;
  };
  const gaveUp = (text: string) => {
    isOver = true;
    void reportArea(null).catch(report);
    giveUp(text);
  };
  const watch = (onView: (view: OverlayView) => void) => {
    // Its own, as the same function may be given twice.
    const tellView = (view: OverlayView) => onView(view);
    watchers.add(tellView);
    if (last) tellView(last);
    return () => void watchers.delete(tellView);
  };

  const look = followLook();
  watchView(
    "overlay",
    (view) => {
      if (last && last.rings !== view.rings) void ring(view.sound).catch(report);
      last = view;
      // First, so that nothing is drawn in another.
      look.set(view.look);
      for (const tellView of watchers) tellView(view);
    },
    (error) => gaveUp(error.message),
  );
  listenToKeys(({ key, down, fine }) => {
    for (const onKey of keys) onKey(key, down, fine);
  });

  const plan = followPlan(() => true);

  return {
    watch,
    watchPlan: (onPlan) => plan.watch(onPlan),
    pinPlan,
    openPlan: () => void openPlan().catch(report),
    startSession: () => void startSession(false).catch(report),
    keepGathering: () => void startSession(true).catch(report),
    endSession: () => void endSession().catch(report),
    dismiss: (seen) => void dismissNotices(seen).catch(report),
    openSettings: () => void openSettings().catch(report),
    openLink: (link) => openLink({ kind: link }),
    reportProblem,
    gaveUp,
    watchMove(onMove) {
      let told = "";
      return watch(({ place, movement }) => {
        const move: MoveView = { place, movement };
        const now = JSON.stringify(move);
        if (now === told) return;
        told = now;
        onMove(move);
      });
    },
    watchLook: (onLook) => look.watch(onLook),
    hasFineKeys: true,
    watchKeys(onKey) {
      const tellKey = (key: MoveKey, isDown: boolean, isFine: boolean) =>
        onKey(key, isDown, isFine);
      keys.add(tellKey);
      return () => void keys.delete(tellKey);
    },
    savePlace: ({ wide = null, high = null, ...place }) =>
      void savePlace({ ...place, wide, high }).catch(report),
    saveParts: (parts) => void saveParts(parts).catch(report),
    // Settings has its own names for them: none of the screen's words get there.
    setParts: (parts) => void tellParts(parts.map(({ id, on }) => ({ id, on }))).catch(report),
    setArea(now) {
      area = now;
      tell();
    },
    leave: () => void leaveOverlay().catch(report),
  };
}
