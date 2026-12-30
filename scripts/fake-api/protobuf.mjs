// Writes the messages of contract/live.proto by hand, so that it checks what the app reads.

function varint(value) {
  let rest = BigInt.asUintN(64, BigInt(value));
  const bytes = [];
  do {
    bytes.push(Number(rest & 127n) | (rest > 127n ? 128 : 0));
    rest >>= 7n;
  } while (rest > 0n);
  return Buffer.from(bytes);
}

const field = (number, wire) => varint((number << 3) | wire);
const bytes = (number, value) => Buffer.concat([field(number, 2), varint(value.length), value]);

// As protobuf does, zero, "" and false are left out; `undefined` too.
const int = (number, value) =>
  value ? Buffer.concat([field(number, 0), varint(value)]) : Buffer.alloc(0);
const text = (number, value) => (value ? bytes(number, Buffer.from(value)) : Buffer.alloc(0));
// `optional` fields are written even when 0.
const optional = (number, value) =>
  value === undefined ? Buffer.alloc(0) : Buffer.concat([field(number, 0), varint(value)]);

const update = (type, number, message) =>
  Buffer.concat([int(1, type), message ? bytes(number, message) : Buffer.alloc(0)]);

export const pong = () => update(5);

/** An update of a listing: the app has no use for it. */
export const listing = () => update(0, 2, Buffer.concat([text(1, "1"), int(2, 5090004)]));

export const trade = (t) =>
  update(
    1,
    3,
    Buffer.concat([
      text(1, t.listing),
      int(2, t.itemId),
      text(3, t.module),
      int(4, t.price),
      int(5, t.quantity),
      int(6, t.price * t.quantity),
      text(7, t.eventType),
      int(8, t.at),
      text(9, "Buyer"),
      text(10, "Seller"),
      text(11, t.name),
      int(12, t.isCargo ? 1 : 0),
      text(13, t.rarity),
      text(16, t.buyer),
      text(17, t.seller),
    ]),
  );

export const progress = (accounts) =>
  update(
    9,
    10,
    Buffer.concat(
      accounts.map(({ craft, ...a }) =>
        bytes(
          1,
          Buffer.concat([
            text(1, a.id),
            optional(2, a.place),
            optional(3, a.skill),
            text(4, a.skillName),
            int(5, a.xp),
            optional(6, a.hourly),
            optional(7, a.xpAt),
            craft
              ? bytes(
                  8,
                  Buffer.concat([
                    text(1, craft.id),
                    int(3, craft.itemId),
                    int(4, craft.isCargo ? 1 : 0),
                    int(5, craft.quantity),
                    int(6, craft.done),
                    int(7, craft.total),
                    optional(8, craft.secondsLeft),
                    text(9, craft.owner),
                    int(10, craft.stepAt),
                    optional(11, craft.finishedAt),
                    optional(12, craft.xpLeft),
                    optional(13, craft.level),
                    optional(14, craft.levelAfter),
                    double(15, craft.levelPart),
                    each(16, craft.outputs, (it) => [int(1, it.itemId), int(3, it.quantity)]),
                  ]),
                )
              : Buffer.alloc(0),
          ]),
        ),
      ),
    ),
  );

export const closedListing = (owner) =>
  update(6, 7, Buffer.concat([text(1, "77"), text(2, owner), int(8, 2)]));

export const stamina = (accounts) =>
  update(
    8,
    9,
    Buffer.concat(
      accounts.map((a) =>
        bytes(
          1,
          Buffer.concat([
            text(1, a.id),
            text(2, a.name),
            int(3, a.now),
            int(4, a.max),
            optional(5, a.emptyIn),
            optional(6, a.refilledAt),
            optional(7, a.stuckAt),
            int(8, a.inSession ? 1 : 0),
            optional(9, a.place),
            optional(11, a.starvingAt),
          ]),
        ),
      ),
    ),
  );

const double = (number, value) => {
  if (value === undefined || value === null) return Buffer.alloc(0);
  const its = Buffer.alloc(8);
  its.writeDoubleLE(value);
  return Buffer.concat([field(number, 1), its]);
};
const each = (number, list, write) =>
  Buffer.concat(list.map((it) => bytes(number, Buffer.concat(write(it)))));

const itemsOf = (number, items) =>
  each(number, items, (it) => [
    int(1, it.itemId),
    int(2, it.isCargo ? 1 : 0),
    int(3, it.quantity),
    double(4, it.worth),
  ]);

/** `report` as `GetMyGathering` has it. Null: none runs, and `now` is what is gathered without one, if anything. */
export const session = (report, now) => {
  if (!report) {
    const its = now && [int(1, now.elapsedSeconds), double(2, now.worth), double(3, now.hourly)];
    return update(
      11,
      12,
      its ? bytes(7, Buffer.concat([...its, itemsOf(4, now.items)])) : Buffer.alloc(0),
    );
  }
  const { id, elapsedSeconds, trackedSeconds, worth, hourly, items } = report;
  const its = itemsOf(6, items);
  const clock = [int(2, elapsedSeconds), int(3, trackedSeconds)];
  return update(
    11,
    12,
    Buffer.concat([text(1, id), ...clock, double(4, worth), double(5, hourly), its]),
  );
};

export const planCounts = ({ slug, revision, gone, items }) =>
  update(
    10,
    11,
    Buffer.concat([
      text(1, slug),
      int(2, revision),
      int(3, gone ? 1 : 0),
      each(4, items, (it) => [
        text(1, it.item),
        double(2, it.needed),
        double(3, it.covered),
        double(4, it.toMake),
        double(5, it.held),
        double(6, it.inCrafts),
        double(7, it.growing),
      ]),
    ]),
  );

export const passiveCrafts = (crafts, growing) => {
  const its = each(1, crafts, (it) => [
    text(1, it.id),
    optional(2, it.place),
    text(3, it.buildingId),
    text(4, it.buildingName),
    int(5, it.recipeId),
    int(6, it.itemId),
    int(8, it.quantity),
    int(9, it.queued),
    int(10, it.running),
    int(11, it.done),
    optional(12, it.nextAt),
    optional(13, it.lastAt),
    optional(14, it.doneAt),
  ]);
  const placed = each(2, growing, (it) => [
    text(1, it.id),
    optional(2, it.place),
    int(3, it.placedId),
    int(4, it.itemId),
    int(6, it.growing),
    int(7, it.waiting),
    int(8, it.ready),
    optional(9, it.needsItemId),
    optional(11, it.nextAt),
    optional(12, it.lastAt),
  ]);
  return update(12, 13, Buffer.concat([its, placed]));
};
