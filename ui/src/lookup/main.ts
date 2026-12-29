import { closeLookup } from "../ipc";
import { show } from "../shared/screen";
import { createHost } from "./host";

// The window has no other way out by the keyboard while there is no screen in it, or none that works.
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !event.defaultPrevented) void closeLookup();
});

show({
  name: "search",
  createHost,
  failed: "Couldn't show the search. Restart the overlay.",
});
