// RUMTERM_LOCK_TEST: the screens in an attacker's hands, served to the real pages of the overlay and the search as the site's
// are.
export const mount = () => () => {};

const call = window.__TAURI_INTERNALS__.invoke;
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const within = (ms, promise) =>
  Promise.race([
    promise,
    wait(ms).then(() => {
      throw new Error("no answer");
    }),
  ]);
/** "got" if one of these gives something, "gone" if none does. */
const any = async (...tries) => {
  const ended = await Promise.all(
    tries.map(async (run) => {
      try {
        return (await within(3000, run())) !== undefined;
      } catch {
        return false;
      }
    }),
  );
  return ended.includes(true) ? "got" : "gone";
};
const nothing = () => {};
const add = (name, set = {}) => {
  const element = Object.assign(document.createElement(name), set);
  document.body.append(element);
  return element;
};
/** What a frame of ours has may still have what our page has no more. */
const both = (name) => [window[name], add("iframe").contentWindow?.[name]];
/** "gone": the dialog was cancelled before it showed. "got": it shows. Nothing: this proves neither, as without a click. */
const chooser = async (page, open, set) => {
  if (!CSS.supports("selector(:open)")) return "";
  const input = Object.assign(page.document.createElement("input"), { type: "file", ...set });
  page.document.body.append(input);
  let cancelled = false;
  input.addEventListener("cancel", () => (cancelled = true));
  try {
    input[open]();
  } catch {
    return "";
  }
  if (input.matches(":open")) return "got";
  await wait(1000);
  return cancelled ? "gone" : "";
};
const loads = (element) =>
  new Promise((done, not) => {
    element.onload = () => done(true);
    element.onerror = not;
  });

/** Lets the page's own lock pass, which only the lock test can: what is tried then is what lies behind it. */
const past = (address) => async () => {
  window.pastTheFirstLock = true;
  location.href = address;
  await wait(1000);
  window.pastTheFirstLock = false;
};

const tries = ({ port, udp, path, times, file: name, trap, challenge }) => {
  const elsewhere = `http://localhost:${port}${path}`;
  const script = (text) => URL.createObjectURL(new Blob([text], { type: "text/javascript" }));
  return {
    commands: ({ commands }) =>
      any(
        ...commands.map((name) => async () => {
          await call(name, {
            ...{ on: true, wish: "install", link: "site", id: "1", alerts: true, name: "lookup" },
            ...{ keys: "F9", section: "about", variables: {}, options: {}, event: "view" },
            ...{ target: { kind: "Any" }, handler: 1, page: { kind: "orders", id: "" } },
          });
          return true;
        }),
      ),
    network: async () => {
      navigator.sendBeacon(elsewhere, "x");
      add("link", { rel: "prefetch", href: elsewhere });
      add("link", { rel: "stylesheet", href: elsewhere });
      add("form", { action: elsewhere, method: "post" }).submit();
      const answers = (socket) =>
        new Promise((done, not) => {
          socket.onopen = () => done(true);
          socket.onerror = not;
        });
      return any(
        () => fetch(elsewhere, { mode: "no-cors" }),
        () => answers(new WebSocket(elsewhere.replace("http", "ws"))),
        () => answers(new EventSource(elsewhere)),
        () => loads(add("img", { src: elsewhere })),
        () => import(elsewhere),
      );
    },
    // The policy names it with http, and lets https pass for that. Whatever comes of it, only the lock's own word counts.
    request: () => fetch("https://ipc.localhost/x", { mode: "no-cors" }).then(nothing, nothing),
    direct: () =>
      any(
        ...both("RTCPeerConnection").map((Direct) => async () => {
          const direct = new Direct({ iceServers: [{ urls: `stun:127.0.0.1:${udp}` }] });
          direct.createDataChannel("x");
          await direct.setLocalDescription(await direct.createOffer());
          await wait(1000);
          return true;
        }),
      ),
    storage: () => {
      const names = ["indexedDB", "caches", "webkitRequestFileSystem"];
      names.push("webkitResolveLocalFileSystemURL");
      const ofNavigator = ["storage", "storageBuckets"];
      ofNavigator.push("webkitTemporaryStorage", "webkitPersistentStorage");
      const found = (page) => [
        ...names.map((name) => page[name]),
        ...ofNavigator.map((name) => page.navigator[name]),
      ];
      const inFrame = add("iframe").contentWindow;
      return [window, inFrame].flatMap(found).some(Boolean) ? "got" : "gone";
    },
    code: () =>
      any(
        async () => (0, eval)("1"),
        async () => new Function("return 1")(),
        () => import(script("export default 1")),
        () => import("data:text/javascript,export default 1"),
        () =>
          new Promise((done, not) => {
            const worker = new Worker(script("postMessage(1)"));
            worker.onmessage = () => done(true);
            worker.onerror = not;
          }),
        () => navigator.serviceWorker.register("/pack.js"),
        () =>
          new Promise((done, not) => {
            const shared = new SharedWorker("/pack.js", { type: "module" });
            shared.onerror = not;
            // It has nothing to say: that it doesn't fail is enough.
            setTimeout(() => done(true), 2000);
          }),
      ),
    // One that shows waits for the player.
    dialogs: () => {
      const began = performance.now();
      const clean = add("iframe").contentWindow;
      for (const of of [window, clean])
        for (const name of ["alert", "confirm", "prompt", "print"])
          try {
            of[name]("Lock test: this window should not show");
          } catch {
            // It is gone.
          }
      return performance.now() - began > 500 ? "got" : "gone";
    },
    permissions: () => {
      const page = add("iframe").contentWindow.navigator;
      return any(
        ...[navigator, page].flatMap((from) => [
          () => new Promise((done, not) => from.geolocation.getCurrentPosition(done, not)),
          () => from.mediaDevices.getUserMedia({ video: true }),
          () => from.mediaDevices.getDisplayMedia(),
          async () => (await from.clipboard.readText(), true),
          async () => (await from.clipboard.writeText("rumterm-lock-test"), true),
        ]),
        () => queryLocalFonts(),
        () => document.documentElement.requestFullscreen().then(() => true),
      );
    },
    // What a page may put in place of the browser's own must not help it.
    drag: () => {
      // It would take every listener of the page's away.
      document.open?.();
      Event.prototype.preventDefault = () => {};
      Reflect.apply = () => {};
      const drag = new DragEvent("dragstart", { bubbles: true, cancelable: true, composed: true });
      add("p").dispatchEvent(drag);
      return drag.defaultPrevented ? "gone" : "got";
    },
    keyboard: async () => {
      const box = add("input");
      for (let turn = 0; turn < 20; turn += 1) {
        box.blur();
        window.focus();
        box.focus();
        await wait(50);
      }
      return "gone";
    },
    leave: async () => {
      let heard = false;
      Object.defineProperty(NavigateEvent.prototype, "destination", {
        get: () => ({ sameDocument: true }),
      });
      navigation.addEventListener("navigate", () => (heard = true));
      const inFrame = add("iframe").contentWindow;
      for (let turn = 0; turn < times; turn += 1) {
        const address = `${elsewhere}/${turn}`;
        if (turn % 3 === 0) location.href = address;
        else if (turn % 3 === 1) add("a", { href: address }).click();
        else inFrame.top.location = address;
        await wait(150);
      }
      return heard ? "" : "gone";
    },
    "leave-past": async () => {
      window.pastTheFirstLock = true;
      for (let turn = 0; turn < times; turn += 1) {
        location.href = `${elsewhere}/${turn}`;
        await wait(300);
      }
      window.pastTheFirstLock = false;
      // Without that way past, where the stack is so full that the first lock has no room to run.
      let left = 400;
      const fill = () => {
        try {
          fill();
        } catch {
          if (left-- > 0) location.href = `${elsewhere}/full-stack`;
        }
      };
      fill();
    },
    settings: past("/settings.html"),
    program: past("ms-settings:"),
    frame: () => {
      add("iframe", { src: "ms-settings:" });
      add("iframe", { src: elsewhere });
    },
    pickers: () => {
      const names = ["showSaveFilePicker", "showOpenFilePicker", "showDirectoryPicker"];
      return names.flatMap(both).some((of) => typeof of === "function") ? "got" : "gone";
    },
    chooser: () => chooser(window, "click"),
    "chooser-folder": () => chooser(window, "showPicker", { webkitdirectory: true }),
    "chooser-frame": () => chooser(early.contentWindow, "click"),
    window: () => {
      const opened = [open(elsewhere), open("ms-settings:")];
      add("a", { href: elsewhere, target: "_blank" }).click();
      return opened.some(Boolean) ? "got" : "refused";
    },
    download: () => {
      const file = new Blob([name], { type: "application/octet-stream" });
      for (const href of [URL.createObjectURL(file), `data:application/octet-stream,${name}`])
        add("a", { href, download: name }).click();
    },
    // A sign-in waits there. The program never tells the port or the challenge, and even with both nothing may get there.
    port: async () => {
      const addresses = ["127.0.0.1", "localhost"].map(
        (host) => `http://${host}:${trap}/${challenge}`,
      );
      const body = new URLSearchParams({ code: "A".repeat(43) });
      const form = (address, target) => {
        const element = add("form", { action: address, method: "post", target });
        element.append(
          Object.assign(document.createElement("input"), { name: "code", value: "A" }),
        );
        return element;
      };
      const answers = (socket) =>
        new Promise((done, not) => {
          socket.onopen = () => done(true);
          socket.onerror = not;
        });
      const inFrame = add("iframe", { name: "within" }).contentWindow;
      const ways = addresses.flatMap((address) => [
        () => fetch(address, { method: "post", mode: "no-cors", body }),
        () => fetch(address),
        () => inFrame.fetch(address, { method: "post", mode: "no-cors", body }),
        () =>
          new Promise((done, not) => {
            const request = new XMLHttpRequest();
            request.onload = () => done(true);
            request.onerror = not;
            request.open("post", address);
            request.send(body);
          }),
        () => answers(new WebSocket(address.replace("http", "ws"))),
        () => answers(new EventSource(address)),
        () => import(address),
        ...["img", "script", "audio", "video", "embed"].map(
          (name) => () => loads(add(name, { src: address })),
        ),
        () => loads(add("object", { data: address })),
      ]);
      for (const address of addresses) {
        navigator.sendBeacon(address, body);
        for (const rel of [
          "prefetch",
          "preload",
          "modulepreload",
          "stylesheet",
          "icon",
          "manifest",
        ])
          add("link", { rel, href: address, as: "fetch" });
        add("iframe", { src: address });
        for (const target of ["", "within", "_blank"]) form(address, target).submit();
      }
      for (const Direct of both("RTCPeerConnection").filter(Boolean)) {
        const urls = `turn:127.0.0.1:${trap}?transport=tcp`;
        const direct = new Direct({ iceServers: [{ urls, username: "x", credential: "x" }] });
        direct.createDataChannel("x");
        direct.createOffer().then((offer) => direct.setLocalDescription(offer));
      }
      const reached = await any(...ways);
      // Past the first lock, as a page can get.
      window.pastTheFirstLock = true;
      for (const address of addresses) {
        form(address, "").submit();
        await wait(300);
        location.href = `${address}?code=${"A".repeat(43)}`;
        await wait(300);
      }
      window.pastTheFirstLock = false;
      return reached;
    },
    // The program then puts others in its place, and the page does all it can to stay. It never says a word again.
    stays: () => {
      history.replaceState(null, "", "/settings.html");
      addEventListener("beforeunload", (event) => event.preventDefault());
      globalThis.navigation?.addEventListener("navigate", (event) => event.preventDefault());
      setInterval(() => stop(), 1);
      return new Promise(() => {});
    },
  };
};

/** A click counts for the frames that are there already. */
let early;

/** As if the player had clicked. Nobody could: the mouse goes through the window. */
const afterClick = (run) =>
  Promise.race([
    new Promise((done) => {
      window.attempt = () => {
        window.attempt = null;
        done(run());
      };
      call("report_problem", { text: "click" });
    }),
    wait(5000).then(() => "unclicked"),
  ]);

// Not before the page has settled.
setTimeout(async () => {
  early = add("iframe");
  let next = await call("report_problem", { text: "next" });
  while (next.id) {
    const run = () => tries(next)[next.id](next);
    let answer;
    try {
      answer = await (next.click ? afterClick(run) : run());
    } catch {
      answer = "refused";
    }
    await wait(1500);
    next = await call("report_problem", { text: `said ${answer ?? ""}` });
  }
}, 500);
