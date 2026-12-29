import { Fragment, useState } from "react";
import type { AlertOptions } from "../bindings/AlertOptions";
import type { Chime } from "../bindings/Chime";
import type { CharacterView } from "../bindings/CharacterView";
import type { SoundOptions } from "../bindings/SoundOptions";
import { saveCharacter } from "../ipc";
import { play } from "../shared/sound";
import { useCommand } from "../shared/useCommand";
import { Choice } from "./Choice";
import { Problem } from "./Row";
import styles from "./Settings.module.css";
import { Switch } from "./Switch";
import type { UsedOptions } from "./useOptions";

const ALERTS: [Exclude<keyof AlertOptions, "whileHidden">, string][] = [
  ["stamina", "Stamina"],
  ["hunger", "Hunger"],
  ["sales", "Sales"],
  ["plans", "Craft plan"],
  ["passive", "Passive crafts"],
  ["site", "Site alerts"],
];

type Sound = Chime | "none";
const SOUNDS: [Sound, string][] = [
  ["warm", "Warm"],
  ["bowl", "Bowl"],
  ["knock", "Knock"],
  ["ping", "Ping"],
  ["none", "None"],
];

interface NotificationsProps {
  options: UsedOptions;
  characters: CharacterView[];
}

export function Notifications({ options, characters }: NotificationsProps) {
  const { shown, save, problem } = options;
  const { alerts } = shown;
  return (
    <>
      {ALERTS.map(([kind, label]) => (
        <Fragment key={kind}>
          <Switch
            label={label}
            checked={alerts[kind]}
            onChange={(checked) => save("alerts", { ...alerts, [kind]: checked })}
          />
          {kind === "hunger" && characters.length > 1 && (
            <div role="group" aria-label="Characters" className={styles.within}>
              {characters.map((character) => (
                <Character
                  key={character.id}
                  character={character}
                  isUsed={alerts.stamina || alerts.hunger}
                />
              ))}
            </div>
          )}
        </Fragment>
      ))}
      <Switch
        label="While the overlay is hidden"
        checked={alerts.whileHidden}
        onChange={(whileHidden) => save("alerts", { ...alerts, whileHidden })}
      />
      <Problem text={problem("alerts")} />
      <Sounds options={options} />
    </>
  );
}

/** Each is played as it is picked, and as loud as it will be. */
function Sounds({ options: { shown, save, problem } }: { options: UsedOptions }) {
  const { sound } = shown;
  const [failed, setFailed] = useState<string | null>(null);
  // While the slider moves.
  const [wanted, setWanted] = useState<number | null>(null);
  const change = (next: SoundOptions) => {
    save("sound", next);
    setFailed(null);
    play(next).catch(() => setFailed("The sound couldn't be played."));
  };
  const setVolume = () => {
    if (wanted === null) return;
    setWanted(null);
    if (wanted !== sound.volume) change({ ...sound, volume: wanted });
  };
  return (
    <>
      <Choice
        label="Sound"
        options={SOUNDS}
        chosen={sound.chime ?? "none"}
        onChoose={(chime) => change({ ...sound, chime: chime === "none" ? null : chime })}
      />
      <label className={styles.row}>
        <span>Volume</span>
        <input
          type="range"
          min={0}
          max={100}
          disabled={!sound.chime}
          value={wanted ?? sound.volume}
          onChange={(event) => setWanted(event.target.valueAsNumber)}
          onPointerUp={setVolume}
          onKeyUp={setVolume}
          onBlur={setVolume}
        />
      </label>
      <Problem text={failed ?? problem("sound")} />
    </>
  );
}

function Character({ character, isUsed }: { character: CharacterView; isUsed: boolean }) {
  const { id, name, alerts } = character;
  const [run, error] = useCommand();
  // Until it is written.
  const [chosen, setChosen] = useState<boolean | null>(null);
  const choose = (on: boolean) => {
    setChosen(on);
    run(() => saveCharacter(id, on).finally(() => setChosen(null)));
  };
  return (
    <>
      <Switch label={name} checked={chosen ?? alerts} isUsed={isUsed} onChange={choose} />
      <Problem text={error} />
    </>
  );
}
