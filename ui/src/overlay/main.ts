import { show } from "../shared/screen";
import { createHost } from "./host";

show({
  name: "overlay",
  createHost: ({ gaveUp }) => createHost(gaveUp),
  failed: "Couldn't show the overlay. Restart it.",
});
