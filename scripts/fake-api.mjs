// `pnpm fake-api [port]`: a made-up API on this computer, to run a debug build against:
// RUMTERM_API_URL=http://localhost:8787 pnpm tauri dev -- -- --always-show
// In a Windows Command Prompt, run `set RUMTERM_API_URL=http://localhost:8787` first. `--always-show` is for without the game.
// It plays the API as far as the program uses it (contract/), and refuses loudly, with a line of `!!!!!!`, what the real one
// would, or what we must never send.
// `curl localhost:8787/do/<name>` makes things happen: an unknown name lists them.
import { createHash, randomBytes } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";
import { createServer } from "node:http";
import { join } from "node:path";
import { WebSocketServer } from "ws";
import * as crafts from "./fake-api/plan.mjs";
import {
  closedListing,
  listing,
  passiveCrafts,
  planCounts,
  pong,
  progress,
  session,
  stamina,
  trade,
} from "./fake-api/protobuf.mjs";
import { answer } from "./fake-api/reads.mjs";
import * as saved from "./fake-api/saved.mjs";
import * as made from "./fake-api/world.mjs";
import { root } from "./lib.mjs";

const { world, PLAYERS } = made;
const port = Number(process.argv[2] ?? 8787);
const ACCESS_LASTS = 90_000;
const NEED_NO_TOKEN = ["ExchangeOverlayCode", "RefreshAccessToken", "EndSession"];

const documents = new Map();
for (const file of await readdir(join(root, "contract/documents"))) {
  const text = await readFile(join(root, "contract/documents", file), "utf8");
  documents.set(file.replace(".graphql", ""), text);
}

/** What the program reads as itself too. */
const reads = new Map();
for (const file of await readdir(join(root, "contract/reads"))) {
  const text = await readFile(join(root, "contract/reads", file), "utf8");
  reads.set(file.replace(".graphql", ""), text);
}

const time = () => new Date().toISOString().slice(11, 23);
const log = (...words) => console.log(time(), ...words);
const refuse = (what) => {
  log("!!!!!! REFUSED:", what);
  return { status: 400, body: { errors: [{ message: what, extensions: { code: "FAKE" } }] } };
};
/** A token in the log is its last 4 characters. */
const short = (token) => `…${token.slice(-4)}`;

// --- Sessions. ---

/** A code that the page got: its player, the challenge it was approved for, and until when it is good. */
const codes = new Map();
/** Refresh token: its player, whether it ended, and the pair it was replaced by. */
const chain = new Map();
const accessTokens = new Map();

function issue(player) {
  const part = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const exp = Math.floor((Date.now() + ACCESS_LASTS) / 1000);
  const claims = { sub: player.id, name: player.name, exp };
  const accessToken = `${part({ alg: "none" })}.${part(claims)}.${randomBytes(24).toString("base64url")}`;
  const refreshToken = randomBytes(32).toString("base64");
  accessTokens.set(accessToken, { player, ends: Date.now() + ACCESS_LASTS });
  chain.set(refreshToken, { player, next: null, used: false, ended: false });
  return { accessToken, refreshToken };
}

function refresh(token) {
  const link = chain.get(token);
  const failed = (error) => {
    log(`refresh ${short(token)} refused: ${error}`);
    return { success: false, accessToken: null, refreshToken: null, error };
  };
  if (!link) return failed("Invalid refresh token.");
  if (link.ended || world.refuseRefresh) {
    world.refuseRefresh = false;
    return failed("Token has been revoked.");
  }
  if (link.next && chain.get(link.next.refreshToken).next) {
    log("!!!!!! a refresh token came back after its replacement was used");
    return failed("Token has already been used.");
  }
  link.next ??= issue(link.player);
  log(`refresh ${short(token)} -> ${short(link.next.refreshToken)}`);
  return { success: true, ...link.next, error: null };
}

/** The player clicked "Approve" on the page below. */
function approve(challenge) {
  const code = randomBytes(32).toString("base64url");
  codes.clear();
  if (world.signInFails !== "spent") {
    codes.set(code, { player: PLAYERS[world.nextPlayer], challenge, until: Date.now() + 60_000 });
  }
  if (world.signInFails === "spent") world.signInFails = null;
  log("approved a sign-in");
  return code;
}

const challengeOf = (secret) => createHash("sha256").update(secret).digest("hex");

function end(token) {
  for (const [code, { challenge }] of codes) {
    if (challenge === challengeOf(token)) codes.delete(code);
  }
  for (let at = token; at; at = chain.get(at)?.next?.refreshToken) {
    const link = chain.get(at);
    if (link) link.ended = true;
  }
  log(`session ended with ${short(token)}`, chain.get(token)?.next ? "(an old token)" : "");
}

const playerOf = (token) => {
  const access = accessTokens.get(token);
  return access && access.ends > Date.now() ? access.player : null;
};

// --- GraphQL. ---

const OPERATIONS = {
  async ExchangeOverlayCode({ code, secret }) {
    await new Promise((done) => setTimeout(done, world.signInTakes));
    const approved = codes.get(code);
    codes.delete(code);
    if (approved?.challenge !== challengeOf(secret) || approved.until < Date.now()) {
      const error = "This sign-in is no longer valid. Try again.";
      return { exchangeOverlayCode: { success: false, error } };
    }
    // The secret is the session's first refresh token.
    chain.set(secret, { player: approved.player, next: null, used: false, ended: false });
    const answer = refresh(secret);
    if (world.signInFails === "lost") {
      world.signInFails = null;
      return null;
    }
    return { exchangeOverlayCode: answer };
  },
  async RefreshAccessToken({ refreshToken }) {
    const answer = refresh(refreshToken);
    if (world.slowRefresh) await new Promise((done) => setTimeout(done, 6000));
    return { refreshAccessToken: answer };
  },
  EndSession({ refreshToken }) {
    end(refreshToken);
    return { endSession: true };
  },
  GetMyLinkedAccounts: (_, player) => ({
    myLinkedAccounts: player.linked.map(({ id, name }) => ({ entityId: id, name })),
  }),
  GetMyRunningGathering() {
    if (world.loading) throw new Error("GATHERING_REFUSED");
    return { myRunningGathering: made.report() };
  },
  GetMyGathering(_, player) {
    if (world.loading) throw new Error("GATHERING_REFUSED");
    const report = made.report();
    const accounts = [player, ...player.linked].map(({ id, name }) => ({
      entityId: id,
      name,
      included: world.included.includes(id),
    }));
    return { myGathering: { runningId: report?.id ?? null, report, sessions: [], accounts } };
  },
  StartGathering: ({ accounts }, player) => begin(accounts, player, false),
  KeepGathering: ({ accounts }, player) => begin(accounts, player, true),
  StopGathering() {
    changeGathering();
    ACTIONS.end();
    return { stopGathering: true };
  },
  CreateSavedCraftPlan: ({ input }) => saved.create(input, world.fullOfPlans),
  UpdateSavedCraftPlan: ({ slug, input, baseRevision }) => saved.update(slug, input, baseRevision),
  DeleteSavedCraftPlan: ({ slug }) => saved.remove(slug),
  GetMyOrders: () => ({
    myOrders: made.sellOrders().map((itemId) => ({ listing: { itemId, isCargoItem: false } })),
  }),
  GetMyBuyOrders: () => ({
    myBuyOrders: made.buyOrders().map((itemId) => ({ itemId, isCargoItem: false })),
  }),
  GetMyAlertEvents: ({ first }) => ({ myAlertEvents: { nodes: world.alerts.slice(0, first) } }),
  GetSearchCatalogue() {
    if (world.noCatalogue) throw new Error("NO_CATALOGUE");
    return { allItems: made.catalogue };
  },
};

/** What a screen brought. Any query will do: its `data` is made from the file `fake-api/reads/<operation>.json`. */
async function read(request, { query, variables, ...others }) {
  const name = /(?:^|\})\s*query\s+(\w+)/.exec(query)?.[1];
  if (!name) return refuse("a read that is no query");
  if (Object.keys(others).length > 0) return refuse(`${name} came with ${Object.keys(others)}`);
  const token = request.headers.authorization?.replace("Bearer ", "");
  const player = token && playerOf(token);
  if (!player) {
    log("read", name, "-> not authenticated");
    return { status: 200, body: failure("AUTH_NOT_AUTHENTICATED") };
  }
  if (world.untrustedReads || world.untrustedRead === name) {
    log("read", name, "-> untrusted");
    return { status: 400, body: failure("UNTRUSTED_DOCUMENT") };
  }
  log("read", name, short(token), player.name);
  try {
    // These change with what happens here. A plan costed with nothing held doesn't.
    if (name === "CraftPlan" && variables.plan?.inventories?.length > 0) {
      return { status: 200, body: { data: crafts.costing() } };
    }
    const isLive = ["GetMyGathering", "GetMyLinkedAccounts"].includes(name);
    const data = isLive
      ? OPERATIONS[name](variables, player)
      : (saved.READS[name]?.(variables) ?? (await answer(name, variables)));
    return { status: 200, body: { data } };
  } catch (error) {
    return refuse(`no answer to ${name} in scripts/fake-api/reads: ${error.message}`);
  }
}

function changeGathering() {
  if (!world.refuseStart) return;
  world.refuseStart = false;
  throw new Error("GATHERING_REFUSED", { cause: "Wait a moment before you try again." });
}

async function graphql(request, body) {
  const asked = JSON.parse(body);
  if (asked.operationName === undefined) return read(request, asked);
  const { operationName, query, variables } = asked;
  if (reads.has(operationName) && reads.get(operationName) === query) {
    return read(request, { query, variables });
  }
  const token = request.headers.authorization?.replace("Bearer ", "");
  if (documents.get(operationName) !== query) {
    return refuse(`${operationName} isn't the site's document, byte for byte`);
  }
  const declared = new Set([...query.split("{")[0].matchAll(/\$(\w+)/g)].map((match) => match[1]));
  const unknown = Object.keys(variables).filter((name) => !declared.has(name));
  if (unknown.length > 0) return refuse(`${operationName} has no variable ${unknown}`);
  if (NEED_NO_TOKEN.includes(operationName) && token !== undefined) {
    return refuse(`${operationName} came with an Authorization header`);
  }
  if (world.untrusted) return { status: 400, body: failure("UNTRUSTED_DOCUMENT") };
  const player = token && playerOf(token);
  if (!NEED_NO_TOKEN.includes(operationName) && !player) {
    log(operationName, "-> not authenticated");
    return { status: 200, body: failure("AUTH_NOT_AUTHENTICATED") };
  }
  log(operationName, token ? short(token) : "", player ? player.name : "");
  const writes = /^(Start|Stop)Gathering$|SavedCraftPlan$/.test(operationName);
  if (writes && world.slow) await new Promise((done) => setTimeout(done, 6000));
  try {
    const data = await OPERATIONS[operationName](variables, player);
    if (data === null) return null;
    if (writes && world.dropAnswer) {
      world.dropAnswer = false;
      return null;
    }
    return { status: 200, body: { data } };
  } catch (error) {
    return { status: 200, body: failure(error.message, error.cause) };
  }
}

const failure = (code, message = "No.") => ({
  data: null,
  errors: [{ message, extensions: { code } }],
});

// --- The socket. ---

const sockets = new Set();

function connected(socket) {
  if (sockets.size > 0) log("!!!!!! REFUSED: a second socket is open");
  const state = {
    socket,
    player: null,
    items: new Set(),
    filtered: false,
    stamina: false,
    progress: false,
    crafts: false,
    session: false,
    now: false,
    passive: false,
    plan: null,
  };
  sockets.add(state);
  log("socket opened");
  socket.on("message", (data) => received(state, data));
  socket.on("close", (code) => {
    sockets.delete(state);
    clearTimeout(state.waiting);
    log(`socket closed (${code})`);
  });
  state.waiting = setTimeout(() => {
    if (!state.player) log("!!!!!! nobody identified on the socket within 5 s");
  }, 5000);
}

function received(state, data) {
  if (data.length > 4000) {
    log(`!!!!!! REFUSED: a socket message of ${data.length} bytes`);
    state.socket.close(1009);
    return;
  }
  const message = JSON.parse(data.toString());
  const items = message.items ?? [];
  switch (message.type) {
    case "identify":
      state.player = playerOf(message.token);
      state.token = message.token;
      log(`socket identify ${short(message.token)} -> ${state.player?.name ?? "ignored"}`);
      return;
    case "subscribe":
      for (const key of items) state.items.add(key);
      state.filtered ||= items.length > 0 || (message.indexSlugs ?? []).length > 0;
      state.stamina ||= message.gatheringStamina === true;
      state.progress ||= message.gatheringProgress === true;
      state.crafts ||= message.currentCrafts === true;
      state.session ||= message.gatheringSession === true;
      state.now ||= message.gatheringNow === true;
      state.passive ||= message.passiveCrafts === true;
      if (message.plan !== undefined) {
        state.plan = message.plan;
        log(`socket plan ${state.plan}`);
        sendPlan(state);
        return;
      }
      log(`socket subscribe ${items.length} (of ${state.items.size}), ${data.length} bytes`);
      if (!state.filtered) log("!!!!!! no filter: this socket gets the whole market");
      if (state.items.size > 500) log("!!!!!! over 500 items: the server ignores more");
      sendStamina(state);
      sendProgress(state);
      sendSession(state);
      sendPassive(state);
      return;
    case "unsubscribe":
      for (const key of items) state.items.delete(key);
      if (message.plan !== undefined && message.plan === state.plan) state.plan = null;
      log(`socket unsubscribe ${items.length} (of ${state.items.size})`);
      return;
    case "overlay":
      log(`socket overlay sounds for [${message.sounds.join(" ")}]`);
      if (message.sounds.length > 50) log("!!!!!! REFUSED: sounds for more than 50");
      return;
    case "ping":
      state.socket.send(pong());
      return;
    default:
      log("!!!!!! REFUSED: a socket message of type", message.type);
  }
}

/** Private messages stop 30 s after the token's end. */
const hears = (state) =>
  state.player && accessTokens.get(state.token).ends + 30_000 > Date.now() ? state.player : null;

const accountsOf = (player) => [player, ...player.linked];
const mostOf = (player, id) => 200 + accountsOf(player).findIndex((it) => it.id === id) * 40;

/** `news`: by account, what is told in this message alone. */
function sendStamina(state, news = {}) {
  const player = hears(state);
  if (!player || !state.stamina) return;
  const all = accountsOf(player).map((account, index) => {
    const max = mostOf(player, account.id);
    const now = world.drained[account.id] ?? max;
    const works = ["works", "cycles"].includes(world.does[account.id]) && !world.steady;
    return {
      id: account.id,
      name: account.name,
      now,
      max,
      emptyIn: works && now > 20 ? Math.round(now / 2) : undefined,
      inSession: isInSession(account.id),
      place: world.noPlace ? undefined : index,
      starvingAt: world.starvingAt[account.id],
      ...news[account.id],
    };
  });
  state.socket.send(stamina(all.filter(({ id }) => !world.away.has(id))));
}

/** While nothing is gathered what is crafted, for who asks: else it is empty. An older server sends nothing. */
function sendProgress(state) {
  const player = hears(state);
  if (!player || !state.progress || world.noProgress) return;
  const all = accountsOf(player).map(({ id }, place) => ({ id, place, ...world.progress[id] }));
  const isLate = ({ stepAt }) => Date.now() - stepAt >= 180_000;
  const gathers = world.session || (state.now && world.now);
  const told = gathers
    ? all.filter(({ id, xpAt, craft }) => (world.now || isInSession(id)) && (xpAt || craft))
    : all
        .filter(({ craft }) => state.crafts && craft && !isLate(craft))
        .map(({ id, place, craft }) => ({ id, place, craft }));
  state.socket.send(progress(told));
}
const tellProgress = () => sockets.forEach(sendProgress);
setInterval(() => {
  if (!world.session) tellProgress();
}, 10_000);

// An older server sends none of these three.
function sendSession(state) {
  if (!hears(state) || !state.session || world.noLive) return;
  state.socket.send(session(made.report(), state.now ? made.report(world.now) : null));
}
const tellSession = () => sockets.forEach(sendSession);

function sendPassive(state) {
  const player = hears(state);
  if (!player || !state.passive || world.noLive) return;
  state.socket.send(passiveCrafts(crafts.passive(player), crafts.placed(player)));
}

function sendPlan(state) {
  if (!hears(state) || !state.plan || world.noLive) return;
  const { revision, gone } = crafts.plan;
  const items = gone ? [] : crafts.counts();
  state.socket.send(planCounts({ slug: state.plan, revision, gone, items }));
}
/** Does this to the plan's items, and tells of it. */
const onPlan = (change) => () => {
  change();
  sockets.forEach(sendPlan);
  sockets.forEach(sendPassive);
};
setInterval(() => {
  if (crafts.work()) sockets.forEach(sendPassive);
}, 1000);
setInterval(() => {
  if (world.session || world.now) tellSession();
}, 30_000);

const SKILLS = { 3: "Carpentry", 8: "Leatherworking", 13: "Cooking", 2: "Forestry", 9: "Hunting" };

function gainXp(id, skill, amount) {
  const its = (world.progress[id] ??= {});
  const had = its.skills?.[skill] ?? world.xpBefore;
  its.skills = { ...its.skills, [skill]: had + amount };
  Object.assign(its, { skill, skillName: SKILLS[skill], xp: had + amount, xpAt: Date.now() });
  its.hourly = world.isYoung ? undefined : 118_400 + (had % 900);
}

/**
 * `craft-<own or other>-<item>-<quantity>-<steps>-<skill>-<owner>-<another item>`: begins it. Each step is 1.6 seconds, some
 * are crits. Of another item it gives as many.
 */
function craft(what) {
  const [who, itemId, quantity, steps, skill, owner, also] = what.split("-");
  const id = who === "own" ? own() : other();
  clearInterval(world.crafts[id]);
  const its = (world.progress[id] ??= {});
  const total = Number(steps) * 10;
  const next = {
    id: `81071992547409${Date.now() % 100_000}`,
    itemId: Number(itemId),
    quantity: Number(quantity),
    done: 0,
    total,
    owner,
    outputs: (also ? [itemId, also] : []).map((id) => ({ itemId: Number(id), quantity })),
  };
  const step = () => {
    if (world.isPaused) return;
    next.done = Math.min(total, next.done + (Math.random() < 0.2 ? 20 : 10));
    next.stepAt = Date.now();
    next.secondsLeft = Math.round(((total - next.done) / 11.5) * 1.6);
    // An older server says nothing of it. Much of it brings levels.
    const xpLeft = Math.round(((total - next.done) / 11.5) * 53) || undefined;
    if (!world.noXp) {
      const levels = Math.floor(xpLeft / 2_000);
      Object.assign(next, {
        xpLeft,
        level: undefined,
        levelAfter: undefined,
        levelPart: undefined,
      });
      if (levels) Object.assign(next, { level: 62, levelAfter: 62 + levels });
      else if (xpLeft) next.levelPart = xpLeft / 2_000;
    }
    if (next.done === total) {
      next.finishedAt = Date.now();
      clearInterval(world.crafts[id]);
    }
    its.craft = next;
    if (!world.noXp && (world.session || world.now)) gainXp(id, Number(skill), 53);
    tellProgress();
  };
  step();
  world.crafts[id] = setInterval(step, 1600);
}

const isInSession = (id) =>
  world.session !== null &&
  !world.outside.has(id) &&
  (world.included.length === 0 || world.included.includes(id));

/** A second of the game: two less at work, and seven more at rest. After ten seconds without any the server says so. */
function live1s(player) {
  const news = {};
  for (const { id } of accountsOf(player)) {
    const max = mostOf(player, id);
    const does = world.does[id];
    if (!does) continue;
    const now = world.drained[id] ?? max;
    const rests = does === "rests" || (does === "cycles" && world.resting?.has(id));
    const next = rests ? Math.min(max, now + 7) : Math.max(0, now - 2);
    world.drained[id] = next;
    if (max - next > 60) world.tired.add(id);
    if (next > max / 10) delete world.emptyAt[id];
    else if (world.emptyAt[id] === undefined) world.emptyAt[id] = Date.now();
    else if (world.emptyAt[id] && Date.now() - world.emptyAt[id] > 10_000) {
      world.emptyAt[id] = null;
      news[id] = { stuckAt: Date.now() };
      log(`${id} is out of stamina`);
      if (does === "cycles") (world.resting ??= new Set()).add(id);
    }
    if (next === max && world.tired.delete(id)) {
      news[id] = { refilledAt: Date.now() };
      log(`${id} is full again`);
      if (does === "rests") delete world.does[id];
      // It works on in 40 seconds: the overlay's list goes after 30.
      else setTimeout(() => world.resting.delete(id), 40_000);
    }
  }
  return news;
}

function sell(mine, player = PLAYERS[world.nextPlayer]) {
  const sale = {
    listing: "8107199254740993001",
    itemId: 5090004,
    name: "Exquisite Rope",
    rarity: "Common",
    module: "idc-14",
    price: 41,
    quantity: 10,
    eventType: "buy",
    at: Date.now(),
    seller: mine ? player.id : made.STRANGER,
    buyer: made.STRANGER,
  };
  for (const { socket } of sockets) socket.send(trade(sale));
}

setInterval(() => {
  for (const state of sockets) {
    if (!state.filtered) {
      for (let count = 0; count < 200; count++) state.socket.send(listing());
    } else if (state.items.size > 0) {
      state.socket.send(listing());
    }
  }
  const [player] = PLAYERS;
  if (Object.keys(world.does).length === 0 || world.steady) return;
  const news = live1s(player);
  for (const state of sockets) sendStamina(state, news);
}, 1000);

// --- What can be made to happen. ---

const own = () => PLAYERS[0].id;
const other = () => PLAYERS[0].linked[0].id;
/** When the player's own character starves. */
function eats(starvingAt) {
  world.starvingAt[own()] = starvingAt;
  tellStamina();
}

const tellStamina = (news) => sockets.forEach((state) => sendStamina(state, news));
const does = (id, what) => () => {
  world.does[id] = what;
  tellStamina();
};
const toggle = (set, id) => () => {
  if (!set.delete(id)) set.add(id);
  tellStamina();
};
/** `keep`: with what is gathered without a session. */
function begin(accounts, player, keep) {
  const own = [player, ...player.linked].map(({ id }) => id);
  if (accounts.length === 0 || accounts.some((id) => !own.includes(id))) {
    log("!!!!!! REFUSED: a start with no account, or with a stranger's");
    throw new Error("GATHERING_REFUSED");
  }
  changeGathering();
  world.included = accounts;
  return { startGathering: ACTIONS.start(keep) };
}

/** Only what is being crafted goes on. */
function forgetXp() {
  for (const its of Object.values(world.progress))
    for (const key of Object.keys(its)) if (key !== "craft") delete its[key];
}
const ACTIONS = {
  start(keep) {
    const isKept = made.startSession(keep === true);
    if (!isKept) forgetXp();
    tellStamina();
    tellProgress();
    tellSession();
    return isKept;
  },
  end() {
    world.session = null;
    tellStamina();
    tellProgress();
    tellSession();
  },
  // The pinned plan: sap, and boards of logs.
  "plan-gather"() {
    onPlan(crafts.gather)();
    made.gain(6110022, 45);
    // The session is later to count it.
    setTimeout(tellSession, 12_000);
  },
  "plan-buy": onPlan(crafts.buy),
  "plan-craft": onPlan(() => crafts.begin()),
  "plan-collect": onPlan(() => crafts.collect()),
  "plan-cancel": onPlan(() => crafts.cancel(20)),
  "plan-changed": onPlan(() => (crafts.plan.revision += 1)),
  "plan-gone": onPlan(() => (crafts.plan.gone = !crafts.plan.gone)),
  // Five crafts, two at a time, in half a minute.
  passive: onPlan(() => crafts.place()),
  "passive-collect": onPlan(crafts.collectPassive),
  "passive-cancel": onPlan(crafts.cancelPassive),
  // Four mushrooms that want water after 10 seconds, and are ready 10 seconds after they got it.
  grow: onPlan(crafts.plant),
  "grow-water": onPlan(crafts.water),
  "grow-harvest-one": onPlan(() => crafts.harvest(1)),
  "grow-harvest": onPlan(() => crafts.harvest()),
  // As a server that tells of no session, plan or passive craft.
  "no-live": () => (world.noLive = !world.noLive),
  // Stamina, with a session or without: of the player's own character, and of the other one.
  work: does(own(), "works"),
  "work-other": does(other(), "works"),
  rest: does(own(), "rests"),
  "rest-other": does(other(), "rests"),
  // Work, no stamina, rest and work again, over and over.
  cycle: does(own(), "cycles"),
  "cycle-other": does(other(), "cycles"),
  "all-full"() {
    world.drained = {};
    world.does = {};
    tellStamina();
  },
  /** Logs off, or is back. */
  away: toggle(world.away, own()),
  "away-other": toggle(world.away, other()),
  /** Left out of the session, or in it. */
  "outside-other": toggle(world.outside, other()),
  "no-place"() {
    world.noPlace = !world.noPlace;
    tellStamina();
  },
  // Gathers without a session, and stops.
  "now-gather"() {
    if (world.session) return;
    if (!world.now) forgetXp();
    made.gatherNow();
    gainXp(own(), 2, 41);
    tellProgress();
    tellSession();
  },
  "now-stop"() {
    world.now = null;
    forgetXp();
    tellProgress();
    tellSession();
  },
  gain() {
    made.gain();
    tellSession();
  },
  // No stamina to craft on, or it is back.
  "pause-craft": () => (world.isPaused = !world.isPaused),
  /** XP of something that is no craft. */
  "forestry-xp"() {
    gainXp(own(), 2, 41);
    tellProgress();
  },
  "young-xp": () => (world.isYoung = !world.isYoung),
  "xp-million": () => (world.xpBefore = 1_046_200),
  "no-progress": () => (world.noProgress = !world.noProgress),
  stuck() {
    world.drained[own()] = 3;
    // It is said once.
    world.emptyAt[own()] = null;
    tellStamina({ [own()]: { stuckAt: Date.now() } });
  },
  refill() {
    world.drained[own()] = 200;
    tellStamina({ [own()]: { refilledAt: Date.now() } });
  },
  hungry: () => eats(Date.now() + 14 * 60_000),
  starving: () => eats(0),
  eat: () => eats(undefined),
  sell: () => sell(true),
  "sell-other": () => sell(false),
  closed: () => sockets.forEach(({ socket, player }) => socket.send(closedListing(player.id))),
  "site-alert": () =>
    world.alerts.unshift({
      id: `a${Date.now()}`,
      title: "Peerless Plank under 100hc",
      body: "3 stacks in R14, from 92hc.",
    }),
  drop: () => sockets.forEach(({ socket }) => socket.terminate()),
  verify: () => sockets.forEach(({ socket }) => socket.close(1008, "verify")),
  down() {
    world.down = true;
    ACTIONS.drop();
  },
  up: () => (world.down = false),
  revoke: () => (world.refuseRefresh = true),
  "slow-refresh": () => (world.slowRefresh = !world.slowRefresh),
  // The next code is refused, or the answer to it is lost.
  "signin-spent": () => (world.signInFails = "spent"),
  "signin-lost": () => (world.signInFails = "lost"),
  // The app gives up after 15 seconds.
  "signin-slow": () => (world.signInTakes = 8000),
  "signin-hangs": () => (world.signInTakes = 20_000),
  "signin-quick": () => (world.signInTakes = 0),
  steady: () => (world.steady = !world.steady),
  "no-catalogue": () => (world.noCatalogue = !world.noCatalogue),
  // The next start or end.
  "refuse-start": () => (world.refuseStart = true),
  "drop-answer": () => (world.dropAnswer = true),
  "full-of-plans": () => (world.fullOfPlans = !world.fullOfPlans),
  // Every start and end takes 6 seconds.
  slow: () => (world.slow = !world.slow),
  loading: () => (world.loading = !world.loading),
  untrusted: () => (world.untrusted = !world.untrusted),
  "untrusted-reads": () => (world.untrustedReads = !world.untrustedReads),
  // The one that the site may not know yet.
  "untrusted-markets": () =>
    (world.untrustedRead = world.untrustedRead ? null : "GetMyOrdersAtMarkets"),
  unpriced: () => (world.unpriced = !world.unpriced),
  "many-orders": () => (world.manyOrders = !world.manyOrders),
  "other-account": () => (world.nextPlayer = 1 - world.nextPlayer),
};

// --- HTTP. ---

/** Of the site: where the player approves a sign-in, and where the program sends the browser after that. */
const SIGN_IN_PAGES = {
  "/overlay/sign-in": `<h1>Sign in RumTerm Overlay as ${PLAYERS[0].name}?</h1><button>Approve</button>
<script>
  document.querySelector("button").onclick = async () => {
    const [, challenge, port] = /^#([0-9a-f]{64})\\.(\\d{4,5})$/.exec(location.hash);
    const asked = await fetch("/overlay/approve?challenge=" + challenge, { method: "POST" });
    const { code } = await asked.json();
    const form = document.createElement("form");
    form.method = "post";
    form.action = "http://127.0.0.1:" + port + "/" + challenge;
    const field = document.createElement("input");
    Object.assign(field, { type: "hidden", name: "code", value: code });
    form.append(field);
    document.body.append(form);
    form.submit();
  };
</script>`,
  "/overlay/sign-in/approved": "<h1>Approved</h1>",
  "/overlay/sign-in/failed": "<h1>The sign-in failed</h1>",
};

const server = createServer(async (request, response) => {
  const { pathname, searchParams } = new URL(request.url, "http://localhost");
  const json = ({ status, body }) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(body));
  };
  if (pathname.startsWith("/do/")) {
    const name = pathname.slice(4);
    if (/^craft-(own|other)-\d+-\d+-\d+-\d+/.test(name)) {
      craft(name.slice(6));
      json({ status: 200, body: "ok" });
      return;
    }
    if (!Object.hasOwn(ACTIONS, name)) {
      json({ status: 404, body: Object.keys(ACTIONS) });
      return;
    }
    ACTIONS[name]();
    log(`--- ${name}`);
    json({ status: 200, body: "ok" });
  } else if (world.down) {
    response.writeHead(503, { "content-type": "text/html" });
    response.end("<html>Down</html>");
  } else if (Object.hasOwn(SIGN_IN_PAGES, pathname)) {
    response.writeHead(200, { "content-type": "text/html", "referrer-policy": "origin" });
    response.end(`<!doctype html><title>Fake RumTerm</title>${SIGN_IN_PAGES[pathname]}`);
  } else if (pathname === "/overlay/approve" && request.method === "POST") {
    json({ status: 200, body: { code: approve(searchParams.get("challenge")) } });
  } else if (pathname === "/graphql" && request.method === "POST") {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const answer = await graphql(request, Buffer.concat(chunks).toString());
    if (answer) json(answer);
    else request.socket.destroy();
  } else if (pathname === "/icons/index.json") {
    json({ status: 200, body: made.iconIndex });
  } else {
    json({ status: 404, body: null });
  }
});

const live = new WebSocketServer({ noServer: true });
server.on("upgrade", (request, socket, head) => {
  if (world.down) {
    socket.end("HTTP/1.1 503 Service Unavailable\r\n\r\n");
    return;
  }
  live.handleUpgrade(request, socket, head, connected);
});
server.listen(port, "localhost", () => log(`the fake API is at http://localhost:${port}`));
