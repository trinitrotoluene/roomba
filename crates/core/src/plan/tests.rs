use serde_json::json;

use super::*;
use crate::data::{Gathered, Reading};

const START: i64 = 1_800_000_000_000;

/// 100 logs and 20 hides are needed, and so much is there.
fn read(logs: i64, hides: i64) -> PlanRead {
    let row = |item: &str, needed: i64, had: i64| json!({ "item": item, "needed": needed, "fromInventory": had, "fromLeftovers": 0, "owned": 0 });
    PlanRead::new(
        json!({ "slug": "Logs000001", "role": "OWNER", "luck": "AVERAGE", "revision": 3 }),
        json!({ "average": { "rows": [row("1", 100, logs), row("2", 20, hides)] } }),
    )
}

struct World {
    plan: Plan,
    gathering: Gathering,
    random: Random,
    ticket: u64,
}

impl World {
    fn new() -> Self {
        let mut plan = Plan::default();
        plan.follow(Some("Logs000001"), START);
        Self {
            plan,
            gathering: Gathering::default(),
            random: Random::new(1),
            ticket: 0,
        }
    }

    fn session(&mut self, logs: i64, now: i64) -> Vec<Enough> {
        self.gathers(Some("a"), logs, now)
    }

    fn gathers(&mut self, session: Option<&str>, logs: i64, now: i64) -> Vec<Enough> {
        let logs = Gathered {
            key: "1".to_owned(),
            quantity: logs,
            worth: None,
        };
        let reading = Reading {
            loot: None,
            id: session.map(str::to_owned),
            elapsed_seconds: 0,
            tracked_seconds: 0,
            worth: 0.0,
            hourly: None,
            items: vec![logs],
        };
        let is_any = session.is_some() || reading.items[0].quantity > 0;
        self.gathering.read(is_any.then_some(reading), false, now);
        self.plan.look(&self.gathering, now)
    }

    fn asks(&mut self, now: i64) -> bool {
        let before = self.ticket;
        let ticket = &mut self.ticket;
        self.plan.ask(now, |_| {
            *ticket += 1;
            Ticket(*ticket)
        });
        self.ticket != before
    }

    fn answers(&mut self, answer: Result<Option<PlanRead>, ReadFailure>, now: i64) {
        let ticket = Ticket(self.ticket);
        let random = &mut self.random;
        let catalogue = Catalogue::default();
        self.plan.answered(ticket, answer, &catalogue, random, now);
    }

    fn told(&mut self, revision: i64, counts: &[(&str, [f64; 6])], now: i64) {
        let counts = counts.iter().map(|(item, count)| {
            let [needed, covered, to_make, held, in_crafts, growing] = *count;
            let count = PlanCount {
                needed,
                covered,
                to_make,
                held,
                in_crafts,
                growing,
            };
            ((*item).to_owned(), count)
        });
        let told = PlanTold {
            slug: "Logs000001".to_owned(),
            revision,
            gone: false,
            counts: counts.collect(),
        };
        self.plan.told(told, now);
    }

    /// So many seconds after the start it is asked for next.
    fn asks_in(&self) -> i64 {
        (self.plan.deadline().unwrap() - START) / SECOND
    }
}

#[test]
fn a_failure_is_tried_again_soon() {
    let mut world = World::new();
    world.asks(START);
    world.answers(Ok(Some(read(40, 0))), START);
    let mut now = START + 67 * SECOND;
    for _ in 0..5 {
        assert!(world.asks(now));
        world.answers(Err(ReadFailure::Refused), now);
        now += 56 * SECOND;
    }
    world.asks(now);
    world.answers(Err(ReadFailure::Refused), now);
    world.plan.retry_failed(now + 5 * SECOND);
    assert!(!world.asks(now + 5 * SECOND));
    assert!(world.asks(now + 10 * SECOND));
}

#[test]
fn figures_are_as_old_as_what_was_told_last() {
    let mut world = World::new();
    let pin = Pin::new("a".to_owned(), "Logs000001".to_owned());
    let logs = ("1", [100.0, 40.0, 0.0, 40.0, 0.0, 0.0]);
    world.asks(START);
    world.answers(Ok(Some(read(40, 0))), START);
    world.told(3, &[logs], START + SECOND);
    // While the server tells of it, a costing that fails makes nothing old.
    let now = START + 600 * SECOND;
    assert!(world.asks(now));
    world.answers(Err(ReadFailure::Refused), now);
    assert_eq!(
        world.plan.view(Some(&pin)).unwrap().view.state,
        PlanState::Ok
    );
    world.plan.connection_lost(now + SECOND);
    let view = world.plan.view(Some(&pin)).unwrap().view;
    assert_eq!(view.state, PlanState::Failed);
    assert_eq!(view.read_at, Some(now + SECOND));
}

#[test]
fn a_plan_is_costed_every_minute_unless_the_server_tells_how_it_stands() {
    let mut world = World::new();
    let logs = ("1", [100.0, 40.0, 0.0, 40.0, 0.0, 0.0]);
    assert!(world.asks(START));
    world.answers(Ok(Some(read(40, 0))), START);
    assert!((60..=66).contains(&world.asks_in()));
    world.told(3, &[logs], START + SECOND);
    assert_eq!(world.asks_in(), 600);
    // It was changed on the site: at once, but only once a minute if the answer is no newer.
    world.told(4, &[logs], START + 20 * SECOND);
    assert!(world.asks(START + 20 * SECOND));
    world.answers(Ok(Some(read(40, 0))), START + 21 * SECOND);
    world.told(4, &[logs], START + 22 * SECOND);
    assert_eq!(world.asks_in(), 80);

    // What is to be made has no step in the costing.
    let mut world = World::new();
    world.asks(START);
    world.told(3, &[("1", [100.0, 40.0, 60.0, 40.0, 0.0, 0.0])], START);
    world.answers(Ok(Some(read(40, 0))), START);
    assert_eq!(world.asks_in(), 60);

    // Without a connection as if it had never told, and its last word stands until the next answer.
    let mut world = World::new();
    world.asks(START);
    world.told(3, &[logs], START);
    world.answers(Ok(Some(read(40, 0))), START);
    assert!(world.asks_in() >= 600);
    world.plan.connection_lost(START + 30 * SECOND);
    assert_eq!(world.asks_in(), 60);
    assert!(world.plan.counts.is_some());
    assert!(world.asks(START + 60 * SECOND));
    world.answers(Ok(Some(read(40, 0))), START + 60 * SECOND);
    assert!(world.plan.counts.is_none());
}

#[test]
fn a_plan_that_is_gone_is_asked_for_more_and_more_seldom_until_it_is_back() {
    let mut world = World::new();
    world.asks(START);
    world.answers(Ok(Some(read(40, 0))), START);
    let mut asked = 0;
    for turn in 1..=20 * 12 {
        let now = START + turn * 5 * SECOND;
        world.plan.retry_failed(now);
        if world.asks(now) {
            asked += 1;
            world.answers(Ok(None), now);
        }
    }
    // After a minute, and then 2, 4, 5 and 5 minutes later.
    assert_eq!(asked, 5);
    let now = START + 21 * 60 * SECOND;
    world.told(3, &[], now);
    assert!(!world.plan.is_gone && world.asks(now));
}

#[test]
fn a_craft_is_of_the_output_that_the_plan_lacks_and_stays_so_while_it_runs() {
    let meat_and_pelts = |id: &str| Craft {
        id: id.to_owned(),
        item: "meat".to_owned(),
        quantity: 840,
        outputs: vec![("meat".to_owned(), 840), ("pelt".to_owned(), 630)],
        xp: None,
        progress: 0,
        total: 1,
        seconds_left: None,
        owner: None,
        step_at_ms: 0,
        finished_at_ms: None,
    };
    let needs = |needed: f64, covered: f64| [needed, covered, 0.0, covered, 0.0, 0.0];
    let mut world = World::new();
    let meat = ("meat".to_owned(), 840);
    let pelts = ("pelt".to_owned(), 630);
    // The plan isn't read yet.
    world.plan.settle(std::iter::once(&meat_and_pelts("a")));
    assert_eq!(world.plan.made_by(&meat_and_pelts("a")), meat);
    world.asks(START);
    world.answers(Ok(Some(read(0, 0))), START);
    let mut made = |craft: Craft, counts: &[(&str, [f64; 6])]| {
        world.told(3, counts, START);
        world.plan.settle(std::iter::once(&craft));
        world.plan.made_by(&craft)
    };
    // Counted from its start, the craft has all the pelts that are needed, and nothing needs the meat.
    let covered = ("pelt", needs(623.0, 630.0));
    assert_eq!(made(meat_and_pelts("a"), &[covered]), pelts);
    // It lacks more of another in the middle of it.
    let both = [("pelt", needs(623.0, 600.0)), ("meat", needs(900.0, 0.0))];
    assert_eq!(made(meat_and_pelts("a"), &both), pelts);
    assert_eq!(made(meat_and_pelts("b"), &both), meat);
    // An older server names only the main output.
    let mut old = meat_and_pelts("c");
    old.outputs.clear();
    assert_eq!(made(old, &[covered]), meat);
    assert_eq!(made(meat_and_pelts("d"), &[("log", needs(5.0, 0.0))]), meat);
}

/// What happens in a story.
enum Told {
    /// The server tells of the logs: what is needed, covered, held, and of that in crafts.
    Counts(f64, f64, f64, f64),
    /// Of the 100 needed there are so many, of these so many are in crafts, and of these so many grow.
    Grows(f64, f64, f64),
    /// The plan is costed, and has so many logs.
    Read(i64),
    /// The session has so many logs.
    Gain(i64),
    /// No session runs, and so many logs were gathered. 0: none are.
    Without(i64),
    Lost,
}

#[test]
fn to_go_and_enough_are_right_after_each_event() {
    use Told::{Counts, Gain, Grows, Lost, Read, Without};
    const GATHERED: Option<bool> = Some(false);
    const CRAFTED: Option<bool> = Some(true);
    // After so many seconds this is told: so many are to go, and what there is now enough of was crafted, or else gathered.
    type Story = &'static [(i64, Told, i64, Option<bool>)];
    let stories: &[(&str, Story)] = &[
        (
            "gathered, and the session says so later",
            &[
                (0, Read(40), 60, None),
                (0, Gain(5), 60, None),
                (1, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (9, Counts(100.0, 98.0, 98.0, 0.0), 2, None),
                (12, Counts(100.0, 101.0, 101.0, 0.0), 0, None),
                (24, Gain(66), 0, GATHERED),
                (30, Gain(69), 0, None),
            ],
        ),
        (
            "gathered without a session, and told of with the third gather",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (0, Without(0), 60, None),
                (9, Counts(100.0, 101.0, 101.0, 0.0), 0, None),
                (21, Without(61), 0, GATHERED),
                (30, Without(70), 0, None),
            ],
        ),
        (
            "crafts count from their start and are told of as the last is collected",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (0, Read(40), 60, None),
                (5, Counts(100.0, 80.0, 80.0, 40.0), 20, None),
                (9, Counts(100.0, 100.0, 100.0, 60.0), 0, None),
                (200, Counts(100.0, 100.0, 100.0, 20.0), 0, None),
                (300, Counts(100.0, 100.0, 100.0, 0.0), 0, CRAFTED),
                // They are made into something: none are needed any more.
                (310, Counts(0.0, 0.0, 0.0, 0.0), 0, None),
            ],
        ),
        (
            "what the next step used is not to go again",
            &[
                (0, Counts(60.0, 60.0, 60.0, 0.0), 0, None),
                (5, Counts(0.0, 0.0, 0.0, 0.0), 0, None),
            ],
        ),
        (
            "a passive batch, collected in parts",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (5, Counts(100.0, 100.0, 100.0, 60.0), 0, None),
                (3_600, Counts(100.0, 100.0, 100.0, 30.0), 0, None),
                (3_605, Counts(100.0, 100.0, 100.0, 0.0), 0, CRAFTED),
            ],
        ),
        (
            "harvested, and not crafted",
            &[
                (0, Grows(40.0, 0.0, 0.0), 60, None),
                (5, Grows(100.0, 60.0, 60.0), 0, None),
                (60, Grows(100.0, 30.0, 30.0), 0, None),
                (70, Grows(100.0, 0.0, 0.0), 0, None),
            ],
        ),
        (
            "crafted and collected as some still grow, then harvested",
            &[
                (0, Grows(40.0, 0.0, 0.0), 60, None),
                (5, Grows(70.0, 30.0, 0.0), 30, None),
                (10, Grows(100.0, 60.0, 30.0), 0, None),
                (20, Grows(100.0, 30.0, 30.0), 0, None),
                (30, Grows(100.0, 0.0, 0.0), 0, None),
            ],
        ),
        (
            "bought",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (60, Counts(100.0, 100.0, 100.0, 0.0), 0, None),
                // Gathered long after.
                (100, Gain(0), 0, None),
                (110, Gain(5), 0, None),
            ],
        ),
        (
            "cancelled",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (5, Counts(100.0, 100.0, 100.0, 60.0), 0, None),
                (20, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
            ],
        ),
        (
            "the connection comes back",
            &[
                (0, Counts(100.0, 40.0, 40.0, 0.0), 60, None),
                (5, Counts(100.0, 100.0, 100.0, 60.0), 0, None),
                (10, Lost, 0, None),
                (15, Counts(100.0, 100.0, 100.0, 0.0), 0, CRAFTED),
                (20, Lost, 0, None),
                (25, Counts(100.0, 100.0, 100.0, 0.0), 0, None),
            ],
        ),
        (
            "a server that tells of no counts",
            &[
                (0, Read(40), 60, None),
                (5, Gain(5), 60, None),
                (40, Gain(65), 60, None),
                (66, Read(100), 0, GATHERED),
                (132, Read(100), 0, None),
            ],
        ),
    ];
    for (name, story) in stories {
        let mut world = World::new();
        for (after, told, to_go, enough) in *story {
            let now = START + after * SECOND;
            let news = match told {
                Counts(needed, covered, held, in_crafts) => {
                    let logs = [*needed, *covered, 0.0, *held, *in_crafts, 0.0];
                    world.told(3, &[("1", logs)], now);
                    world.plan.look(&world.gathering, now)
                }
                Grows(held, in_crafts, growing) => {
                    let logs = [100.0, *held, 0.0, *held, *in_crafts, *growing];
                    world.told(3, &[("1", logs)], now);
                    world.plan.look(&world.gathering, now)
                }
                Read(logs) => {
                    world.plan.restart(now);
                    assert!(world.asks(now));
                    world.answers(Ok(Some(read(*logs, 0))), now);
                    world.plan.look(&world.gathering, now)
                }
                Gain(logs) => world.session(*logs, now),
                Without(logs) => world.gathers(None, *logs, now),
                Lost => {
                    world.plan.connection_lost(now);
                    Vec::new()
                }
            };
            let logs = world.plan.stand()["1"];
            let told = news.first().map(|it| it.is_crafted);
            let lack = whole(logs.needed - logs.covered).max(0);
            assert_eq!((lack, told), (*to_go, *enough), "{name}: {after} s");
        }
    }
}
