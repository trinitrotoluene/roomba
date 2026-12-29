import { startWithWindows } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { Problem } from "./Row";
import { Switch } from "./Switch";

export function General({ startsWithWindows }: { startsWithWindows: boolean }) {
  const [run, error] = useCommand();
  return (
    <>
      <Switch
        label="Start with Windows"
        checked={startsWithWindows}
        onChange={(on) => run(() => startWithWindows(on))}
      />
      <Problem text={error} />
    </>
  );
}
