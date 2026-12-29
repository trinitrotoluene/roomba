import type { Corner } from "../bindings/Corner";
import type { Movement } from "../bindings/Movement";
import { Choice } from "./Choice";
import { PartList } from "./PartList";
import type { KnownPart } from "./parts";
import { Problem } from "./Row";
import { Switch } from "./Switch";
import type { UsedOptions } from "./useOptions";

/** Laid out as on the screen. */
const CORNERS: [Corner, string][] = [
  ["topLeft", "Top left"],
  ["topRight", "Top right"],
  ["bottomLeft", "Bottom left"],
  ["bottomRight", "Bottom right"],
];

const MOVEMENTS: [Movement, string][] = [
  ["fluid", "Fluid"],
  ["calm", "Calm"],
];

export function Overlay({
  options: { shown, save, problem },
  known,
}: {
  options: UsedOptions;
  known: KnownPart[];
}) {
  const { place, movement, parts, craftXp } = shown;
  const isInCorner = place.x === 0 && place.y === 0;
  return (
    <>
      <Choice
        label="Corner"
        inPairs
        options={CORNERS}
        chosen={isInCorner ? place.corner : null}
        onChoose={(corner) => save("place", { ...place, corner, x: 0, y: 0 })}
      />
      <Choice
        label="Movement"
        options={MOVEMENTS}
        chosen={movement}
        onChoose={(kind) => save("movement", kind)}
      />
      {known.length > 0 && (
        <PartList known={known} saved={parts} onSave={(next) => save("parts", next)} />
      )}
      <Switch
        label="XP from the current craft"
        checked={craftXp}
        onChange={(on) => save("craftXp", on)}
      />
      <Problem text={problem("place", "movement", "parts", "craftXp")} />
    </>
  );
}
