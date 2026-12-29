// Plays the sounds of notifications. They are part of our scripts, so the pages' policy lets in no media and no request.
// Nobody ever clicks the overlay's page before a sound: it plays because the web view's library passes `--autoplay-policy`.
import type { Chime } from "../bindings/Chime";
import type { SoundOptions } from "../bindings/SoundOptions";

const FILES: Record<Chime, () => Promise<{ default: string }>> = {
  warm: () => import("./sounds/warm.mp3?inline"),
  bowl: () => import("./sounds/bowl.mp3?inline"),
  knock: () => import("./sounds/knock.mp3?inline"),
  ping: () => import("./sounds/ping.mp3?inline"),
};

/** How long the output has to start: wireless headphones may take this long. After that a sound would come too late. */
const WAKE_MS = 1_500;
/** An open output costs power, and keeps some computers awake. Closed at once, the end is cut off in slow headphones. */
const REST_MS = 1_000;

/** So long the output is watched at a time. */
const STEP_MS = 120;

let stop: (() => void) | null = null;
/** Counts what was asked, so that one still loading gives way to the next. */
let asked = 0;

/** Plays it once, in place of any other, and says whether it did. Fails if the web view has no output for it. */
export async function play({ chime, volume }: SoundOptions): Promise<boolean> {
  const mine = ++asked;
  stop?.();
  if (!chime || volume === 0) return false;
  const file = await FILES[chime]();
  if (mine !== asked) return false;
  // One for each sound: a page that wasn't clicked may be refused an output, and is given one after a click.
  const output = new AudioContext();
  const close = () => {
    if (stop === close) stop = null;
    if (output.state !== "closed") void output.close();
  };
  stop = close;
  try {
    const base64 = file.default.slice(file.default.indexOf(",") + 1);
    const bytes = Uint8Array.from(atob(base64), (letter) => letter.charCodeAt(0));
    const [buffer] = await Promise.all([output.decodeAudioData(bytes.buffer), start(output)]);
    if (mine !== asked) return false;
    const source = new AudioBufferSourceNode(output, { buffer });
    // As loud as it sounds: half of the way is a quarter of the strength.
    const gain = new GainNode(output, { gain: (volume / 100) ** 2 });
    await settle(output);
    if (mine !== asked) return false;
    source.connect(gain).connect(output.destination);
    source.onended = () => setTimeout(close, REST_MS);
    source.start();
    return true;
  } catch (error) {
    close();
    // Another took its place.
    if (mine === asked) throw error;
    return false;
  }
}

async function start(output: AudioContext) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error("The sound didn't start.")), WAKE_MS);
  });
  await Promise.race([output.resume(), late]).finally(() => clearTimeout(timer));
}

/** An output that was just opened may run ahead of what is heard, and swallow the beginning. Waits until it keeps time. */
async function settle(output: AudioContext) {
  const until = performance.now() + WAKE_MS;
  let isEven = false;
  while (!isEven && performance.now() < until) {
    const [from, at] = [output.currentTime, performance.now()];
    await new Promise((resolve) => setTimeout(resolve, STEP_MS));
    const ahead = (output.currentTime - from) * 1000 - (performance.now() - at);
    isEven = Math.abs(ahead) < STEP_MS / 4;
  }
}
