use super::*;
use crate::api::types::AlertsData;
use crate::catalogue::{Catalogue, CatalogueRead, Item};
use crate::data::{
    Account, Craft, Gathered, Growing, OrderSide, OwnOrders, PassiveCrafts, Progress, Reading,
    SiteAlert, Skill, Stamina, Trade,
};
use crate::game::GameMode;
use crate::input::{Answer, Auth, Loss, Seen, SocketEvent};
use crate::jobs::Failure;
use crate::view::overlay::CrafterView;
use crate::view::overlay::OverlayView;
use crate::view::{
    AccountView, CardKind, FailureReason, HotkeysView, Movement, OptionsView, PlanState, Rarity,
    SessionState, SessionView, SoundOptions,
};

/// Any time will do.
const START: i64 = 1_800_000_000_000;

/// Nobody has signed in yet.
fn new() -> State {
    let build = BuildInfo {
        version: String::new(),
        commit: String::new(),
        dirty: false,
        local: true,
    };
    State::new(
        build,
        Settings::default(),
        Hotkeys::default(),
        String::new(),
        false,
        crate::updates::Setup::NoKey,
        START,
    )
}

/// Signed in, with the game in front. Its first requests are on their way.
fn online() -> State {
    let mut state = new();
    let signed_in = Auth::SignedIn {
        account: Account {
            id: "1".to_owned(),
            name: "Wrenna".to_owned(),
        },
        saved: true,
        refresh_at: Some(START + 240_000),
    };
    tell(&mut state, Answer::Auth(signed_in), START);
    // Its character is new to the settings.
    tell(&mut state, Answer::SettingsSaved(true), START);
    let mode = GameMode::Borderless;
    state.apply(Input::Game(GameState::InFront { mode }), START);
    state
}

/// As if the answer had been waited for.
fn tell(state: &mut State, answer: Answer, now: i64) {
    let ticket = match &answer {
        Answer::Auth(_) => {
            if state.sign_in_ticket.is_none() {
                let (reply, _) = oneshot::channel();
                state.apply(Input::Command(Command::SignIn { reply }), now);
            }
            state.sign_in_ticket.unwrap()
        }
        Answer::Socket(_) => {
            // One that was lost may be due again.
            state.tick(now);
            let mut tickets = (1..=state.jobs.last_ticket).map(Ticket);
            tickets.find(|&it| state.socket.is_current(it)).unwrap()
        }
        _ => state.jobs.ticket(),
    };
    match &answer {
        Answer::Running(_) | Answer::Reading(_) => state.polls.gathering.ask(ticket),
        Answer::Accounts(_) => state.polls.accounts.ask(ticket),
        Answer::SiteAlerts(_) => state.polls.site_alerts.ask(ticket),
        _ => {}
    }
    state.apply(Input::Answer(ticket, answer), now);
}

#[test]
fn gathering_that_is_refused_says_its_age_though_other_answers_come() {
    let mut state = online();
    let reading = Reading {
        loot: None,
        id: Some("session".to_owned()),
        elapsed_seconds: 600,
        tracked_seconds: 600,
        worth: 100.0,
        hourly: None,
        items: Vec::new(),
    };
    tell(&mut state, Answer::Reading(Ok(Some(reading))), START);
    let refused = Answer::Reading(Err(Failure::NotKnown));
    tell(&mut state, refused, START + 10_000);
    tell(&mut state, Answer::Accounts(Ok(Vec::new())), START + 20_000);

    let view = state.overlay(START + 20_000);
    assert!(!state.freshness.is_stale(START + 20_000));
    assert!(view.gathering.is_some_and(|gathering| gathering.stale));
}

#[test]
fn a_clock_set_back_does_not_stall_the_refresh() {
    let mut state = online();
    state.take_jobs();

    let back = START - 3_600_000;
    state.apply(Input::Woke, back);
    let jobs = state.take_jobs();
    let refresh = Job::Refresh { anyway: true };
    assert!(jobs.iter().any(|(_, job)| *job == refresh));
}

/// The player's own craft, with this number for all that has one.
fn progress(craft: i64, number: i64) -> Answer {
    let small = number.signum() as i32 * i32::MAX;
    Answer::Socket(SocketEvent::Progress(vec![Progress {
        account: "1".to_owned(),
        place: None,
        skill: Some(Skill {
            id: small,
            name: String::new(),
            xp: number,
            hourly: Some(number),
            at_ms: number,
        }),
        craft: Some(Craft {
            id: craft.to_string(),
            outputs: Vec::new(),
            xp: None,
            item: "1".to_owned(),
            quantity: number,
            progress: small,
            total: -small,
            seconds_left: Some(small),
            owner: None,
            step_at_ms: number,
            finished_at_ms: Some(number),
        }),
    }]))
}

#[test]
fn what_is_crafted_shows_without_a_session_too_but_no_xp_gained_and_never_to_another_account() {
    let mut state = online();
    let reading = |id: &str| {
        Answer::Reading(Ok(Some(Reading {
            loot: None,
            id: Some(id.to_owned()),
            elapsed_seconds: 600,
            tracked_seconds: 600,
            worth: 0.0,
            hourly: None,
            items: Vec::new(),
        })))
    };
    // Of each its craft, and whether it has XP gained.
    let crafts = |state: &State, now| {
        let crafting = state.overlay(now).crafting.into_iter();
        let craft = |it: CrafterView| (it.craft.map(|craft| craft.id), it.skill.is_some());
        crafting.map(craft).collect::<Vec<_>>()
    };
    let one = |has_xp| vec![(Some("1".to_owned()), has_xp)];
    // The server may tell of a session that began before its own message does.
    tell(&mut state, progress(1, 5), START);
    assert_eq!(crafts(&state, START), one(false));
    tell(&mut state, reading("a"), START);
    assert_eq!(crafts(&state, START), one(true));
    tell(&mut state, Answer::Reading(Ok(None)), START + 1_000);
    assert_eq!(crafts(&state, START + 1_000), one(false));
    tell(
        &mut state,
        Answer::Socket(SocketEvent::Progress(Vec::new())),
        START + 2_000,
    );
    assert!(crafts(&state, START + 2_000).is_empty());
    tell(&mut state, progress(1, 5), START + 2_000);

    tell(&mut state, reading("b"), START + 2_000);
    let out = Auth::SignedOut { reason: None };
    tell(&mut state, Answer::Auth(out), START + 3_000);
    let other = Auth::SignedIn {
        account: Account {
            id: "9".to_owned(),
            name: "Tobin".to_owned(),
        },
        saved: true,
        refresh_at: None,
    };
    tell(&mut state, Answer::Auth(other), START + 4_000);
    tell(&mut state, reading("c"), START + 5_000);
    assert!(state.overlay(START + 5_000).gathering.is_some());
    assert!(crafts(&state, START + 5_000).is_empty());
}

/// What the player does: over to the browser, start a session there, back to the game.
#[test]
fn a_session_started_on_the_site_is_looked_for_as_the_player_comes_back() {
    let mut state = online();
    let asked = |state: &mut State| {
        let jobs = state.take_jobs();
        let found = jobs.iter().find(|(_, job)| *job == Job::Running);
        found.map(|(ticket, _)| *ticket)
    };
    let first = asked(&mut state).expect("asked at the start");
    state.apply(Input::Answer(first, Answer::Running(Ok(None))), START);

    state.apply(Input::Game(GameState::Behind), START + 1_000);
    assert_eq!(asked(&mut state), None);
    let mode = GameMode::Borderless;
    state.apply(Input::Game(GameState::InFront { mode }), START + 6_000);
    assert!(asked(&mut state).is_some());
}

/// The first message says so, with a session or without one: an older server never sends any.
#[test]
fn a_session_is_seen_as_the_server_tells_of_it_and_asked_for_seldom_until_the_connection_is_lost() {
    const MINUTE: i64 = 60_000;
    let mut state = online();
    let reading = |logs: i64| Reading {
        loot: None,
        id: Some("a".to_owned()),
        elapsed_seconds: 600,
        tracked_seconds: 600,
        worth: 0.0,
        hourly: None,
        items: vec![Gathered {
            key: "1".to_owned(),
            quantity: logs,
            worth: None,
        }],
    };
    let told = |state: &mut State, reading, now| {
        state.take_jobs();
        tell(state, Answer::Socket(SocketEvent::Session(reading)), now);
    };
    let next = |state: &State| state.polls.gathering.deadline().unwrap();
    let session = |state: &State| state.session_view().state;

    told(&mut state, None, START);
    assert_eq!(session(&state), SessionState::Idle);
    assert_eq!(next(&state), START + 5 * MINUTE);
    state.take_urgent();
    told(&mut state, Some(reading(1)), START + 1_000);
    assert_eq!(session(&state), SessionState::Running);
    assert!(state.take_urgent());
    told(&mut state, Some(reading(3)), START + 2_000);
    let view = state.overlay(START + 2_000).gathering.unwrap();
    assert_eq!(view.items[0].last_gain.unwrap().quantity, 2);
    assert_eq!(next(&state), START + 2_000 + 5 * MINUTE);

    let lost = Answer::Socket(SocketEvent::Lost(Loss::Network));
    tell(&mut state, lost, START + 3_000);
    assert_eq!(next(&state), START + 33_000);
    told(&mut state, None, START + 9_000);
    assert_eq!(session(&state), SessionState::Idle);
    assert_eq!(next(&state), START + 9_000 + 5 * MINUTE);
}

#[test]
fn passive_crafts_show_without_a_session_and_are_told_of_until_they_are_collected() {
    let mut state = online();
    let mut now = START;
    let mut told = |state: &mut State, running: i32, done: i32| {
        now += 1_000;
        let crafts = PassiveCrafts {
            account: "1".to_owned(),
            place: Some(0),
            building: "80".to_owned(),
            building_name: "Kiln".to_owned(),
            recipe: 70,
            item: "7".to_owned(),
            quantity: 4,
            queued: 0,
            running,
            done,
            next_at_ms: None,
            last_at_ms: None,
            done_at_ms: Some(now),
        };
        let crafts = Vec::from_iter((running + done > 0).then_some(crafts));
        tell(
            state,
            Answer::Socket(SocketEvent::Passive(crafts, Vec::new())),
            now,
        );
        let view = state.overlay(now);
        let notices = view.notices.into_iter();
        let notices = notices.map(|it| (it.account, it.building, it.quantity));
        (view.passive.len(), notices.collect::<Vec<_>>())
    };
    let ready = (Some("Wrenna".to_owned()), Some("Kiln".to_owned()), Some(12));
    assert_eq!(told(&mut state, 0, 1), (1, vec![]));
    assert_eq!(told(&mut state, 2, 1), (1, vec![]));
    assert_eq!(told(&mut state, 0, 3), (1, vec![ready]));
    assert_eq!(told(&mut state, 0, 0), (0, vec![]));
    state.settings.alerts.passive = false;
    told(&mut state, 1, 0);
    assert_eq!(told(&mut state, 0, 1), (1, vec![]));
}

/// Tells of kilns that make the same: whose, which, how many run and are done, and when the last was. Returns what the
/// notifications say: which one it is, the kiln, whose, and how much.
fn kilns(
    state: &mut State,
    second: i64,
    told: &[(&str, &str, i32, i32, i64)],
) -> Vec<(String, Option<String>, Option<String>, i64)> {
    let now = START + second * 1_000;
    let crafts = told
        .iter()
        .map(|&(account, kiln, running, done, done_at)| PassiveCrafts {
            account: account.to_owned(),
            place: account.parse().ok(),
            building: kiln.to_owned(),
            building_name: format!("Kiln {kiln}"),
            recipe: 70,
            item: "7".to_owned(),
            quantity: 4,
            queued: 0,
            running,
            done,
            next_at_ms: None,
            last_at_ms: None,
            done_at_ms: (done > 0).then_some(START + done_at * 1_000),
        });
    let crafts = SocketEvent::Passive(crafts.collect(), Vec::new());
    tell(state, Answer::Socket(crafts), now);
    let notices = state.overlay(now).notices.into_iter();
    let notices = notices.map(|it| (it.id, it.building, it.account, it.quantity.unwrap()));
    notices.collect()
}

#[test]
fn crafts_of_one_item_done_within_a_minute_are_one_notification_that_sounds_once() {
    let mut state = online();
    let miri = Account {
        id: "2".to_owned(),
        name: "Miri".to_owned(),
    };
    state.meet([miri].iter(), true);
    let wrenna = || Some("Wrenna".to_owned());
    let (a, b) = (("1", "a", 0, 1, 2), ("1", "b", 0, 1, 20));
    let running = [
        ("1", "a", 1, 0, 0),
        ("1", "b", 1, 0, 0),
        ("2", "c", 1, 0, 0),
    ];
    assert_eq!(kilns(&mut state, 1, &running), []);
    let first = kilns(&mut state, 2, &[a, running[1], running[2]]);
    let id = first[0].0.clone();
    let kiln = |name: &str| Some(format!("Kiln {name}"));
    assert_eq!(first, [(id.clone(), kiln("a"), wrenna(), 4)]);
    let rings = state.bell.rings();

    // No kiln is named for two, and everybody is.
    let both = kilns(&mut state, 20, &[a, b, running[2]]);
    assert_eq!(both, [(id.clone(), None, wrenna(), 8)]);
    let all = kilns(&mut state, 61, &[a, b, ("2", "c", 0, 1, 61)]);
    let names = Some("Wrenna, Miri".to_owned());
    assert_eq!(all, [(id.clone(), None, names, 12)]);
    assert_eq!(state.bell.rings(), rings);

    // One is collected, and more is placed in another.
    let rest = kilns(&mut state, 61, &[b, ("2", "c", 1, 1, 61)]);
    assert_eq!(rest, [(id.clone(), kiln("b"), wrenna(), 4)]);
    // A minute after the first, not after the last.
    let later = kilns(&mut state, 62, &[b, ("2", "c", 0, 2, 62)]);
    assert_eq!((later.len(), later[0].3, later[1].3), (2, 8, 4));
    assert_eq!(later[1].0, id);
    assert_eq!(state.bell.rings(), rings + 1);
    assert_eq!(kilns(&mut state, 63, &[]), []);
}

#[test]
fn what_is_done_after_a_notification_was_dismissed_is_told_of_alone() {
    let mut state = online();
    let a = ("1", "a", 0, 2, 2);
    kilns(&mut state, 1, &[("1", "a", 2, 0, 0), ("1", "b", 1, 0, 0)]);
    let first = kilns(&mut state, 2, &[a, ("1", "b", 1, 0, 0)]);
    let seen = state.overlay(START + 2_000).notices.remove(0);
    let (id, at_ms) = (seen.id, seen.at_ms);
    let dismissed = Input::DismissNotices(vec![Seen { id, at_ms }]);
    state.apply(dismissed, START + 2_000);
    assert_eq!(kilns(&mut state, 3, &[a, ("1", "b", 1, 0, 0)]), []);

    let b = ("1", "b", 0, 1, 10);
    let second = kilns(&mut state, 10, &[a, b]);
    assert_eq!((second.len(), second[0].3), (1, 4));
    assert_ne!(second[0].0, first[0].0);
}

#[test]
fn crafts_things_that_grew_and_buildings_with_several_items_are_apart() {
    let mut state = online();
    let mut read = |second: i64, is_done: bool| {
        let (running, done) = if is_done { (0, 1) } else { (1, 0) };
        let now = START + second * 1_000;
        let craft = |building: &str, item: &str| PassiveCrafts {
            account: "1".to_owned(),
            place: Some(0),
            building: building.to_owned(),
            building_name: "Kiln".to_owned(),
            recipe: item.parse().unwrap(),
            item: item.to_owned(),
            quantity: 4,
            queued: 0,
            running,
            done,
            next_at_ms: None,
            last_at_ms: None,
            done_at_ms: is_done.then_some(now),
        };
        let several = [("b", "7"), ("b", "8"), ("c", "7"), ("c", "8")];
        let crafts = several.iter().chain(&[("a", "7"), ("d", "8")]);
        let crafts = crafts.map(|(building, item)| craft(building, item));
        let grown = Growing {
            account: "1".to_owned(),
            place: Some(0),
            placed: 9,
            item: "7".to_owned(),
            growing: running,
            waiting: 0,
            ready: done,
            needs: None,
            needs_each: Vec::new(),
            next_at_ms: None,
            last_at_ms: None,
        };
        let told = SocketEvent::Passive(crafts.collect(), vec![grown]);
        tell(&mut state, Answer::Socket(told), now);
        state.overlay(now).notices.len()
    };
    assert_eq!(read(1, false), 0);
    // Item 7, item 8, each building with both, and what grew.
    assert_eq!(read(2, true), 5);
}

#[test]
fn what_grew_is_told_of_until_it_is_harvested() {
    let mut state = online();
    let mut now = START;
    let mut told = |state: &mut State, growing: i32, ready: i32| {
        now += 1_000;
        let placed = Growing {
            account: "1".to_owned(),
            place: Some(0),
            placed: 9,
            item: "7".to_owned(),
            growing,
            waiting: 0,
            ready,
            needs: None,
            needs_each: Vec::new(),
            next_at_ms: None,
            last_at_ms: None,
        };
        let growing = SocketEvent::Passive(Vec::new(), vec![placed]);
        tell(state, Answer::Socket(growing), now);
        let notices = state.overlay(now).notices.into_iter();
        let notices = notices.map(|it| (it.grown, it.account, it.building, it.quantity));
        notices.collect::<Vec<_>>()
    };
    let ready = |count| [(true, Some("Wrenna".to_owned()), None, Some(count))];
    assert_eq!(told(&mut state, 4, 0), []);
    assert_eq!(told(&mut state, 0, 4), ready(4));
    assert_eq!(told(&mut state, 0, 1), ready(1));
    assert_eq!(told(&mut state, 0, 0), []);
    state.settings.alerts.passive = false;
    told(&mut state, 1, 0);
    assert_eq!(told(&mut state, 0, 1), []);
}

/// The figures of gathering without a session come with the socket alone.
#[test]
fn gathering_without_a_session_leaves_the_session_idle_until_the_player_starts_one() {
    let mut state = ready_to_click(false);
    let told = |state: &mut State, reading, now| {
        tell(state, Answer::Socket(SocketEvent::Session(reading)), now);
    };
    let without = |logs| Reading {
        loot: None,
        id: None,
        items: vec![Gathered {
            key: "1".to_owned(),
            quantity: logs,
            worth: None,
        }],
        ..a_reading()
    };
    // None: no figures. Else whether they are of no session, and whether XP shows with them.
    let shows = |state: &State, now| {
        let view = state.overlay(now);
        let has_xp = view.crafting.iter().any(|it| it.skill.is_some());
        view.gathering.map(|it| (it.no_session, has_xp))
    };
    let session = |state: &State| state.session_view().state;

    tell(&mut state, progress(1, 5), START);
    assert_eq!(shows(&state, START), None);
    told(&mut state, Some(without(3)), START + 1_000);
    assert_eq!(shows(&state, START + 1_000), Some((true, true)));
    assert_eq!(session(&state), SessionState::Idle);

    state.apply(Input::StartSession { keep: false }, START + 2_000);
    let (ticket, _) = change(&mut state).unwrap();
    told(&mut state, Some(without(4)), START + 2_100);
    let started = Answer::SessionChanged(Ok(()));
    state.apply(Input::Answer(ticket, started), START + 2_200);
    // It was on its way as the session started.
    told(&mut state, Some(without(5)), START + 2_300);
    assert_eq!(session(&state), SessionState::Running);
    assert_eq!(shows(&state, START + 2_300), Some((true, true)));
    let begun = Reading {
        loot: None,
        elapsed_seconds: 0,
        ..a_reading()
    };
    tell(&mut state, Answer::Reading(Ok(Some(begun))), START + 2_500);
    // What was gained before it isn't the session's, and what is being crafted goes on.
    assert_eq!(shows(&state, START + 2_500), Some((false, false)));
    assert!(state.overlay(START + 2_500).crafting[0].craft.is_some());

    // Another began while the connection was gone. Its XP is told of first.
    let lost = SocketEvent::Lost(Loss::Network);
    tell(&mut state, Answer::Socket(lost), START + 3_000);
    tell(
        &mut state,
        Answer::Socket(SocketEvent::Open),
        START + 60_000,
    );
    tell(&mut state, progress(1, 6), START + 60_000);
    let another = Reading {
        loot: None,
        id: Some("another".to_owned()),
        ..a_reading()
    };
    told(&mut state, Some(another), START + 60_000);
    assert_eq!(shows(&state, START + 60_000), Some((false, true)));

    told(&mut state, None, START + 61_000);
    assert_eq!(shows(&state, START + 61_000), None);
    told(&mut state, Some(without(3)), START + 62_000);
    let out = Auth::SignedOut { reason: None };
    tell(&mut state, Answer::Auth(out), START + 63_000);
    assert_eq!(shows(&state, START + 63_000), None);
}

/// How a click on Start went that was made two seconds after the gathering without a session was told of.
fn started(keep: bool, first_xp_at: Option<i64>) -> OverlayView {
    let mut state = ready_to_click(false);
    let without = Reading {
        loot: None,
        id: None,
        ..a_reading()
    };
    tell(&mut state, progress(1, 5), START);
    let told = Answer::Socket(SocketEvent::Session(Some(without)));
    tell(&mut state, told, START);
    state.apply(Input::StartSession { keep }, START + 2_000);
    let (ticket, change) = change(&mut state).unwrap();
    assert_eq!(change == Change::Keep, keep);
    let started = Answer::SessionChanged(Ok(()));
    state.apply(Input::Answer(ticket, started), START + 2_200);
    if let Some(at) = first_xp_at {
        tell(&mut state, progress(1, 6), at);
    }
    let session = Reading {
        loot: None,
        elapsed_seconds: if keep { 602 } else { 0 },
        ..a_reading()
    };
    tell(
        &mut state,
        Answer::Reading(Ok(Some(session))),
        START + 2_500,
    );
    state.overlay(START + 2_500)
}

#[test]
fn a_session_has_the_xp_of_before_it_only_if_it_keeps_it() {
    let xp = |view: &OverlayView| view.crafting[0].skill.as_ref().map(|it| it.xp);
    assert_eq!(xp(&started(false, None)), None);
    // Its own can come before it.
    assert_eq!(xp(&started(false, Some(START + 2_400))), Some(6));
    let kept = started(true, None);
    assert_eq!(xp(&kept), Some(5));
    assert_eq!(
        kept.gathering.unwrap().clock_zero_ms,
        START - 600_000,
        "the screens tell by it that nothing began anew"
    );
}

#[test]
fn gathering_without_a_session_goes_once_nobody_tells_of_it() {
    let mut state = ready_to_click(false);
    let without = Reading {
        loot: None,
        id: None,
        ..a_reading()
    };
    let told = SocketEvent::Session(Some(without));
    tell(&mut state, Answer::Socket(told), START);
    let lost = Answer::Socket(SocketEvent::Lost(Loss::Network));
    tell(&mut state, lost, START + 1_000);
    // It can still be asked whether a session runs.
    tell(&mut state, Answer::Running(Ok(None)), START + 2_000);
    let is_stale = |now| state.overlay(now).gathering.map(|it| it.stale);
    assert_eq!(is_stale(START + 14_999), Some(false));
    assert_eq!(is_stale(START + 15_000), Some(true));
    assert_eq!(
        state.gathering.deadline(START + 15_000),
        Some(START + 75_000)
    );
    assert_eq!(is_stale(START + 75_000), None);
}

/// Numbers that whoever controls the site could send. A sum that overflows ends a debug build, and so this test.
#[test]
fn no_number_of_the_servers_is_too_much() {
    let mut state = online();
    for (index, number) in [i64::MIN, i64::MAX, i64::MIN].into_iter().enumerate() {
        let now = START + 1_000 * index as i64;
        let small = number.signum() as i32 * i32::MAX;
        let reading = Reading {
            loot: None,
            id: Some("session".to_owned()),
            elapsed_seconds: number,
            tracked_seconds: number,
            worth: f64::MAX,
            hourly: Some(f64::MIN),
            items: vec![Gathered {
                key: "1".to_owned(),
                quantity: number,
                worth: None,
            }],
        };
        let read = Answer::Reading(Ok(Some(reading.clone())));
        tell(&mut state, read, now);
        let account = Account {
            id: "1".to_owned(),
            name: "Wrenna".to_owned(),
        };
        let stamina = Stamina {
            account,
            now: small,
            max: -small,
            empty_in_seconds: Some(small),
            refilled_at_ms: Some(number),
            stuck_at_ms: Some(number),
            in_session: true,
            place: None,
            starving_at_ms: Some(number),
        };
        let stamina = SocketEvent::Stamina(vec![stamina]);
        tell(&mut state, Answer::Socket(stamina), now);
        let told = SocketEvent::Session(Some(reading.clone()));
        tell(&mut state, Answer::Socket(told), now);
        let passive = PassiveCrafts {
            account: "1".to_owned(),
            place: None,
            building: String::new(),
            building_name: String::new(),
            recipe: small,
            item: "1".to_owned(),
            quantity: i32::MAX,
            queued: 0,
            running: 0,
            done: i32::MAX,
            next_at_ms: Some(number),
            last_at_ms: Some(number),
            done_at_ms: Some(number),
        };
        let placed = Growing {
            account: "1".to_owned(),
            place: None,
            placed: small,
            item: "1".to_owned(),
            growing: 0,
            waiting: 0,
            ready: i32::MAX,
            needs: None,
            needs_each: Vec::new(),
            next_at_ms: Some(number),
            last_at_ms: Some(number),
        };
        let passive = SocketEvent::Passive(vec![passive; 3], vec![placed; 3]);
        tell(&mut state, Answer::Socket(passive), now);
        let progress = progress(index as i64, number);
        tell(&mut state, progress, now);
        // Two of one listing, which add up in one notice.
        for at_ms in [now, now + 1] {
            let trade = Trade {
                listing: "7".to_owned(),
                key: "1".to_owned(),
                name: "Rope".to_owned(),
                rarity: Rarity::Common,
                quantity: number,
                coins: number,
                module: String::new(),
                order: OrderSide::Sell,
                seller: "1".to_owned(),
                buyer: "2".to_owned(),
                at_ms,
            };
            let trade = SocketEvent::Trade(trade);
            tell(&mut state, Answer::Socket(trade), now);
        }
        state.tick(now);
        assert!(state.overlay(now).gathering.is_some());
        state.deadline(now);
    }
}

/// Plays the engine's part from `from` to `until`: sleeps from one deadline to the next, and answers every question at
/// once, with nothing new or with a failure. Returns when each question was asked, in seconds after `from`.
fn play(state: &mut State, from: i64, until: i64, reachable: bool) -> Vec<(Job, Vec<i64>)> {
    let polled = [
        Job::Running,
        Job::Accounts,
        Job::Orders,
        Job::SiteAlerts,
        Job::Catalogue,
    ];
    let mut asked = polled.map(|job| (job, Vec::new())).to_vec();
    let mut now = from;
    while now < until {
        for (ticket, job) in state.take_jobs() {
            let failure = Failure::Unreachable;
            let answer = match &job {
                Job::Running if reachable => Answer::Running(Ok(None)),
                Job::Running => Answer::Running(Err(failure)),
                Job::Accounts if reachable => Answer::Accounts(Ok(Vec::new())),
                Job::Accounts => Answer::Accounts(Err(failure)),
                Job::Orders if reachable => Answer::Orders(Ok(OwnOrders::default())),
                Job::Orders => Answer::Orders(Err(failure)),
                Job::SiteAlerts if reachable => Answer::SiteAlerts(Ok(Vec::new())),
                Job::SiteAlerts => Answer::SiteAlerts(Err(failure)),
                Job::Catalogue if reachable => Answer::Catalogue(Ok(one_item(now))),
                Job::Catalogue => Answer::Catalogue(Err(failure)),
                // The jobs of the sign-in and the socket stay without an answer.
                _ => continue,
            };
            let (_, times) = asked.iter_mut().find(|(known, _)| *known == job).unwrap();
            times.push((now - from) / 1_000);
            state.apply(Input::Answer(ticket, answer), now);
        }
        let Some(next) = state.deadline(now) else {
            break;
        };
        assert!(next > now, "the engine would never sleep");
        now = next;
        state.tick(now);
    }
    asked
}

fn one_item(read_at: i64) -> CatalogueRead {
    let item = Item {
        key: "1".to_owned(),
        name: "Rope".to_owned(),
        tier: None,
        rarity: Rarity::Common,
        icon: None,
        has_compendium_entry: true,
        cannot_list_on_marketplace: false,
    };
    CatalogueRead {
        catalogue: Catalogue::new(vec![item]),
        read_at,
        has_icons: true,
    }
}

/// A period, in seconds, with the up to a tenth of delay that every one of them gets.
fn is_about(period: i64, wait: i64) -> bool {
    (period..=period + period / 10 + 1).contains(&wait)
}

/// The waits between the times.
fn waits(times: &[i64]) -> Vec<i64> {
    times.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

/// Forgotten in one place, a question would never be asked again, or go on for ever, and nothing would say so.
#[test]
fn every_question_keeps_its_time_online_offline_failing_and_back() {
    const MINUTE: i64 = 60_000;
    let mut state = online();

    // Online: all are asked at once, then each at its own pace.
    let asked = play(&mut state, START, START + 130 * MINUTE, true);
    let day = 24 * 60 * 60;
    for ((job, times), period) in asked.iter().zip([10, 60 * 60, 2 * 60, 60, day]) {
        assert_eq!(times.first(), Some(&0), "{job:?}");
        assert!(
            waits(times).iter().all(|&wait| is_about(period, wait)),
            "{job:?}: {times:?}"
        );
        assert_eq!(times.len() > 1, period < day, "{job:?}");
    }

    // Offline: without the game nothing is asked after a minute, and the engine sleeps for good.
    let gone = START + 131 * MINUTE;
    state.apply(Input::Game(GameState::NotRunning), gone);
    let asked = play(&mut state, gone, gone + 30 * MINUTE, true);
    for (job, times) in &asked {
        assert!(times.iter().all(|&at| at < 60), "{job:?}: {times:?}");
    }
    assert_eq!(state.deadline(gone + 30 * MINUTE), None);

    // Back, but the server is gone: all are asked at once, the items too, which are a day old by now.
    // Then each waits longer from time to time, up to five minutes.
    let back = gone + day * 1_000;
    let mode = GameMode::Borderless;
    state.apply(Input::Game(GameState::InFront { mode }), back);
    let failing_until = back + 40 * MINUTE;
    let asked = play(&mut state, back, failing_until, false);
    for ((job, times), first) in asked.iter().zip([20, 120, 120, 120, 120]) {
        assert_eq!(times.first(), Some(&0), "{job:?}");
        let mut period = first;
        for wait in waits(times) {
            assert!(is_about(period, wait), "{job:?}: {times:?}");
            period = (period * 2).min(300);
        }
        assert_eq!(period, 300, "{job:?}");
    }

    // The socket opens again: nobody waits out their turn, and the pace is the old one.
    tell(&mut state, Answer::Socket(SocketEvent::Open), failing_until);
    let asked = play(&mut state, failing_until, failing_until + 11_000, true);
    for (job, times) in &asked {
        assert_eq!(times.first(), Some(&0), "{job:?}");
    }
}

/// The next to sign in may be somebody else.
#[test]
fn an_answer_to_a_question_from_before_a_sign_out_changes_nothing() {
    let mut state = online();
    let asked = state.take_jobs();
    let (reply, _) = tokio::sync::oneshot::channel();
    state.apply(Input::Command(Command::SignOut { reply }), START);

    let linked = Account {
        id: "2".to_owned(),
        name: "Tobin".to_owned(),
    };
    let entry = |id: &str| SiteAlert {
        id: id.to_owned(),
        title: String::new(),
        body: String::new(),
        is_own_trade: false,
    };
    for (ticket, job) in asked {
        let answer = match job {
            Job::Running => Answer::Running(Ok(Some("session".to_owned()))),
            Job::Accounts => Answer::Accounts(Ok(vec![linked.clone()])),
            Job::Orders => Answer::Orders(Ok(OwnOrders {
                sell: Some(vec!["1".to_owned()]),
                buy: None,
            })),
            Job::SiteAlerts => Answer::SiteAlerts(Ok(vec![entry("old")])),
            _ => continue,
        };
        state.apply(Input::Answer(ticket, answer), START);
    }

    assert!(!state.session.runs());
    assert!(state.accounts.owner(&sale_of(&linked)).is_none());
    assert!(state.own_items.followed().is_empty());
    // Had the late list counted, this one would be news.
    assert!(state.site_list.news(vec![entry("new")]).is_empty());
}

/// Our own notice tells of it, unless the player turned that off or no trades reach us.
#[test]
fn the_sites_alert_for_an_own_sale_shows_only_without_our_own_notice() {
    let mut state = online();
    // As the API answers, newest first.
    let mut told = |sales: bool, entries: &[(&str, Option<&str>)]| {
        state.settings.alerts.sales = sales;
        let nodes = entries
            .iter()
            .map(|(id, kind)| serde_json::json!({ "id": id, "title": id, "kind": kind }));
        let nodes: Vec<_> = nodes.collect();
        let data = serde_json::json!({ "myAlertEvents": { "nodes": nodes } });
        let data: AlertsData = serde_json::from_value(data).unwrap();
        tell(&mut state, Answer::SiteAlerts(data.alerts()), START);
        let notices = state.overlay(START).notices.into_iter();
        notices.filter_map(|it| it.title).collect::<Vec<_>>()
    };
    let sold = Some("my-listing-sold");
    let first = [
        ("stall", Some("stall")),
        ("new", Some("not known yet")),
        ("old", None),
        ("sold", sold),
    ];
    assert!(told(true, &[]).is_empty());
    assert_eq!(told(true, &first), ["stall", "new", "old"]);
    // Turned off, the next one shows, and the one left out stays out.
    assert_eq!(told(false, &first), ["stall", "new", "old"]);
    let next = [("sold again", sold), ("sold", sold)];
    assert_eq!(told(false, &next), ["sold again", "stall", "new", "old"]);

    let mut state = online();
    let lost = Answer::Socket(SocketEvent::Lost(Loss::Network));
    tell(&mut state, lost, START);
    let entry = |id: &str| SiteAlert {
        id: id.to_owned(),
        title: id.to_owned(),
        body: String::new(),
        is_own_trade: true,
    };
    for list in [Vec::new(), vec![entry("sold")]] {
        tell(&mut state, Answer::SiteAlerts(Ok(list)), START);
    }
    assert_eq!(state.overlay(START).notices.len(), 1);
}

fn sale_of(seller: &Account) -> Trade {
    Trade {
        listing: "7".to_owned(),
        key: "1".to_owned(),
        name: "Rope".to_owned(),
        rarity: Rarity::Common,
        quantity: 1,
        coins: 1,
        module: String::new(),
        order: OrderSide::Sell,
        seller: seller.id.clone(),
        buyer: "9".to_owned(),
        at_ms: START,
    }
}

/// Online in interact mode, and a poll has found out whether a session runs.
fn ready_to_click(runs: bool) -> State {
    let mut state = online();
    state.apply(Input::Interact(true), START);
    tell(&mut state, Answer::Reading(Ok(runs.then(a_reading))), START);
    state.take_jobs();
    state
}

fn a_reading() -> Reading {
    Reading {
        loot: None,
        id: Some("session".to_owned()),
        elapsed_seconds: 600,
        tracked_seconds: 600,
        worth: 100.0,
        hourly: None,
        items: Vec::new(),
    }
}

/// The start or end that is to be sent, with its ticket.
fn change(state: &mut State) -> Option<(Ticket, Change)> {
    let jobs = state.take_jobs().into_iter();
    let mut changes = jobs.filter_map(|(ticket, job)| match job {
        Job::ChangeSession { change, .. } => Some((ticket, change)),
        _ => None,
    });
    changes.next()
}

/// The session was ended on the site just as the player clicked "End": the button is "Start" by the second click.
#[test]
fn a_start_right_after_an_end_that_a_poll_found_is_a_second_click() {
    let mut state = ready_to_click(true);
    tell(&mut state, Answer::Reading(Ok(None)), START + 5_000);

    state.apply(Input::StartSession { keep: false }, START + 6_900);
    assert_eq!(change(&mut state), None);
    state.apply(Input::StartSession { keep: false }, START + 7_000);
    let started = change(&mut state).map(|(_, change)| change);
    assert_eq!(started, Some(Change::Start));
}

#[test]
fn a_reading_from_before_an_end_does_not_bring_the_session_back() {
    let mut state = ready_to_click(true);
    state.polls.gathering.restart(START);
    state.tick(START);
    let jobs = state.take_jobs();
    let (old, _) = jobs.iter().find(|(_, job)| *job == Job::Reading).unwrap();
    let old_reading = || Input::Answer(*old, Answer::Reading(Ok(Some(a_reading()))));

    state.apply(Input::EndSession, START);
    let (ticket, _) = change(&mut state).unwrap();
    state.apply(old_reading(), START + 100);
    assert_eq!(state.session_view().state, SessionState::Ending);

    let ended = Answer::SessionChanged(Ok(()));
    state.apply(Input::Answer(ticket, ended), START + 200);
    state.apply(old_reading(), START + 300);
    let view = state.overlay(START + 300);
    assert_eq!(view.session.state, SessionState::Idle);
    assert!(view.gathering.is_none());
}

#[test]
fn a_start_that_worked_after_all_takes_its_failure_away() {
    let mut state = ready_to_click(false);
    state.apply(Input::StartSession { keep: false }, START);
    let (ticket, _) = change(&mut state).unwrap();
    let failed = Answer::SessionChanged(Err(FailureReason::Unsure));
    state.apply(Input::Answer(ticket, failed), START + 20_000);
    assert!(state.session_view().failure.is_some());

    let running = Answer::Running(Ok(Some("session".to_owned())));
    tell(&mut state, running, START + 21_000);
    let expected = SessionView {
        state: SessionState::Running,
        failure: None,
    };
    assert_eq!(state.session_view(), expected);
}

#[test]
fn a_start_that_kept_nothing_runs_and_says_so() {
    let mut state = ready_to_click(false);
    state.apply(Input::StartSession { keep: true }, START);
    let (ticket, _) = change(&mut state).unwrap();
    let started = Answer::SessionChanged(Err(FailureReason::NothingKept));
    state.apply(Input::Answer(ticket, started), START + 200);
    let reading = Answer::Reading(Ok(Some(a_reading())));
    tell(&mut state, reading, START + 500);
    let view = state.session_view();
    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.failure.unwrap().reason, FailureReason::NothingKept);

    tell(&mut state, Answer::Reading(Ok(None)), START + 1_000);
    assert_eq!(state.session_view().failure, None);
}

#[test]
fn signing_out_forgets_a_start_under_way() {
    let mut state = ready_to_click(false);
    state.apply(Input::StartSession { keep: false }, START);
    let (ticket, _) = change(&mut state).unwrap();
    let (reply, _) = tokio::sync::oneshot::channel();
    state.apply(Input::Command(Command::SignOut { reply }), START);

    let started = Answer::SessionChanged(Ok(()));
    state.apply(Input::Answer(ticket, started), START + 1_000);
    assert_eq!(state.session_view().state, SessionState::Unknown);
}

/// The socket was lost at the start. Returns when it was opened again until a minute is over, in milliseconds after the
/// start, if each try fails at once and a poll has this answer every second.
fn tries_of_a_minute(state: &mut State, answers: impl Fn(i64) -> bool) -> Vec<i64> {
    let mut tries = Vec::new();
    for after in (0..60_000).step_by(100) {
        let now = START + after;
        if after % 1_000 == 0 {
            let answer = if answers(after) {
                Ok(Vec::new())
            } else {
                Err(Failure::Unreachable)
            };
            tell(state, Answer::Accounts(answer), now);
        }
        state.tick(now);
        for (ticket, job) in state.take_jobs() {
            if let Job::Socket(SocketJob::Open { .. }) = job {
                tries.push(after);
                lose(state, ticket, Loss::Network, now);
            }
        }
    }
    tries
}

fn lose(state: &mut State, ticket: Ticket, loss: Loss, now: i64) {
    let lost = Answer::Socket(SocketEvent::Lost(loss));
    state.apply(Input::Answer(ticket, lost), now);
}

/// The ticket of the socket that is to be opened.
fn opened(state: &mut State) -> Option<Ticket> {
    let mut jobs = state.take_jobs().into_iter();
    let open = jobs.find(|(_, job)| matches!(job, Job::Socket(SocketJob::Open { .. })));
    open.map(|(ticket, _)| ticket)
}

#[test]
fn the_socket_opens_soon_after_the_server_is_back_but_only_once() {
    let mut state = online();
    let ticket = opened(&mut state).unwrap();
    lose(&mut state, ticket, Loss::Network, START);
    let tries = tries_of_a_minute(&mut state, |after| after >= 40_000);
    let since_back: Vec<i64> = tries.into_iter().filter(|&at| at >= 40_000).collect();
    assert!(
        matches!(since_back[..], [first] if (42_000..=45_100).contains(&first)),
        "{since_back:?}"
    );

    // Polls that never fail bring one try forward, not one each.
    let mut state = online();
    let ticket = opened(&mut state).unwrap();
    lose(&mut state, ticket, Loss::Network, START);
    let tries = tries_of_a_minute(&mut state, |_| true);
    assert!(tries.len() <= 5, "{tries:?}");
}

#[test]
fn after_too_many_connections_the_socket_waits_though_the_server_answers() {
    let mut state = online();
    let ticket = opened(&mut state).unwrap();
    lose(&mut state, ticket, Loss::Busy, START);
    let tries = tries_of_a_minute(&mut state, |after| after >= 10_000);
    assert_eq!(tries.first(), Some(&30_000));
}

/// The first account of a session, with this much stamina.
fn stamina(now: i32, stuck_at_ms: Option<i64>) -> Answer {
    Answer::Socket(SocketEvent::Stamina(vec![Stamina {
        account: Account {
            id: "1".to_owned(),
            name: "Wrenna".to_owned(),
        },
        now,
        max: 200,
        empty_in_seconds: None,
        refilled_at_ms: None,
        stuck_at_ms,
        in_session: true,
        place: None,
        starving_at_ms: None,
    }]))
}

#[test]
fn stamina_says_its_age_once_the_socket_is_gone_though_the_session_is_read() {
    let mut state = online();
    let ticket = opened(&mut state).unwrap();
    let read = |state: &mut State, now| tell(state, Answer::Reading(Ok(Some(a_reading()))), now);
    let age = |state: &State, now| {
        let since = state.overlay(now).stamina.unwrap().stale_since_ms;
        since.map(|since| now - since)
    };
    read(&mut state, START);
    tell(&mut state, stamina(120, None), START);
    lose(&mut state, ticket, Loss::Network, START + 5_000);
    read(&mut state, START + 19_000);
    assert_eq!(age(&state, START + 19_999), None);
    // The engine wakes for it, whatever else it has to do.
    assert_eq!(state.stamina.deadline(START + 19_000), Some(START + 20_000));
    assert_eq!(age(&state, START + 20_000), Some(20_000));

    // An open socket has told nothing of stamina yet.
    tell(
        &mut state,
        Answer::Socket(SocketEvent::Open),
        START + 30_000,
    );
    assert_eq!(age(&state, START + 30_000), Some(30_000));
    tell(&mut state, stamina(100, None), START + 31_000);
    assert_eq!(age(&state, START + 31_000), None);
}

#[test]
fn an_account_that_ran_out_without_a_connection_is_told_of_once() {
    let mut state = online();
    let mut ticket = opened(&mut state).unwrap();
    tell(&mut state, Answer::Reading(Ok(Some(a_reading()))), START);
    let ids = |state: &State| {
        let notices = state.overlay(START).notices.into_iter();
        notices.map(|notice| notice.id).collect::<Vec<_>>()
    };
    // The first connection of all: when it ran out isn't known.
    tell(&mut state, stamina(0, None), START);
    assert!(ids(&state).is_empty());

    tell(&mut state, stamina(120, None), START + 1_000);
    let mut gap = |state: &mut State, from: i64| {
        lose(state, ticket, Loss::Network, from);
        state.tick(from + 10_000);
        ticket = opened(state).unwrap();
    };
    gap(&mut state, START + 2_000);
    tell(&mut state, stamina(0, None), START + 13_000);
    let told = ids(&state);
    assert_eq!(told.len(), 1);

    // Neither the server's own word nor another gap tells it again.
    tell(&mut state, stamina(0, Some(START + 14_000)), START + 14_000);
    gap(&mut state, START + 15_000);
    tell(&mut state, stamina(5, Some(START + 26_000)), START + 26_000);
    assert_eq!(ids(&state), told);

    // Recovered, and out again in front of us: that is another time.
    tell(&mut state, stamina(100, None), START + 27_000);
    tell(&mut state, stamina(0, Some(START + 28_000)), START + 28_000);
    let again = ids(&state);
    assert!(again.len() == 1 && again != told);
}

#[test]
fn hunger_is_told_once_whatever_the_connection_does_and_not_of_who_is_quiet() {
    let mut state = online();
    let hungry = |starving_at_ms| {
        let Answer::Socket(SocketEvent::Stamina(mut message)) = stamina(200, None) else {
            unreachable!()
        };
        message[0].starving_at_ms = starving_at_ms;
        Answer::Socket(SocketEvent::Stamina(message))
    };
    let kinds = |state: &State| {
        let notices = state.overlay(START).notices.into_iter();
        notices.map(|notice| notice.kind).collect::<Vec<_>>()
    };
    let starves = START + 600_000;
    let ticket = opened(&mut state).unwrap();
    tell(&mut state, hungry(Some(starves)), START);
    assert_eq!(kinds(&state), [CardKind::Hungry]);
    let view = state.overlay(START).stamina.unwrap();
    assert_eq!(view.characters[0].starving_at_ms, Some(starves));
    // Full of stamina, hunger alone opens no panel.
    assert!(!view.worth_showing);

    let seen = state.overlay(START).notices.remove(0);
    let (id, at_ms) = (seen.id, seen.at_ms);
    state.notices.dismiss(&[Seen { id, at_ms }]);
    lose(&mut state, ticket, Loss::Network, START + 1_000);
    tell(&mut state, hungry(Some(starves)), START + 60_000);
    state.go_offline();
    state.tick(START + 70_000);
    tell(&mut state, hungry(Some(starves)), START + 80_000);
    assert!(kinds(&state).is_empty());

    state.settings.characters[0].alerts = false;
    tell(&mut state, hungry(Some(0)), starves);
    assert!(kinds(&state).is_empty());
    // Turned on again, it is no news any more.
    state.settings.characters[0].alerts = true;
    tell(&mut state, hungry(Some(0)), starves + 1_000);
    assert!(kinds(&state).is_empty());
}

#[test]
fn a_session_that_starts_or_ends_neither_loses_nor_repeats_an_alert() {
    let mut state = online();
    let told = |state: &State| {
        let notices = state.overlay(START).notices.into_iter();
        notices.map(|notice| notice.id).collect::<Vec<_>>()
    };
    let is = |now, in_session| {
        let Answer::Socket(SocketEvent::Stamina(mut message)) = stamina(now, Some(START)) else {
            unreachable!()
        };
        message[0].in_session = in_session;
        Answer::Socket(SocketEvent::Stamina(message))
    };
    tell(&mut state, is(0, false), START);
    let first = told(&state);
    assert_eq!(first.len(), 1);
    let view = state.overlay(START);
    assert!(view.gathering.is_none() && view.stamina.unwrap().worth_showing);

    tell(&mut state, Answer::Reading(Ok(Some(a_reading()))), START);
    tell(&mut state, is(3, true), START + 1_000);
    assert_eq!(told(&state), first);
    tell(&mut state, Answer::Reading(Ok(None)), START + 2_000);
    tell(&mut state, is(5, false), START + 3_000);
    assert_eq!(told(&state), first);
    tell(&mut state, is(60, false), START + 4_000);
    assert!(told(&state).is_empty());
}

#[test]
fn a_character_turned_off_loses_its_notice_and_stays_off_until_somebody_else_signs_in() {
    let mut state = online();
    tell(&mut state, stamina(0, Some(START)), START);
    let (reply, _) = tokio::sync::oneshot::channel();
    let (id, alerts) = ("1".to_owned(), false);
    let off = Command::SaveCharacter { id, alerts, reply };
    state.apply(Input::Command(off), START);
    tell(&mut state, Answer::SettingsSaved(true), START);
    assert!(state.overlay(START).notices.is_empty());
    tell(&mut state, stamina(0, Some(START + 1_000)), START + 1_000);
    let view = state.overlay(START + 1_000);
    assert!(view.notices.is_empty());
    assert_eq!(view.stamina.unwrap().characters.len(), 1);

    // Over a restart, under another name, and with a character that is new.
    let file = serde_json::to_string(&state.settings).unwrap();
    state.settings = serde_json::from_str(&file).unwrap();
    let account = |id: &str, name: &str| Account {
        id: id.to_owned(),
        name: name.to_owned(),
    };
    state.meet([account("1", "Wren"), account("2", "Miri")].iter(), true);
    let known = |state: &State| {
        let characters = state.settings().characters.into_iter();
        characters
            .map(|it| (it.name, it.alerts))
            .collect::<Vec<_>>()
    };
    let expected = [("Wren".to_owned(), false), ("Miri".to_owned(), true)];
    assert_eq!(known(&state), expected);

    let signed_in = |account| Auth::SignedIn {
        account,
        saved: true,
        refresh_at: None,
    };
    let again = Answer::Auth(signed_in(account("2", "Miri")));
    tell(&mut state, again, START);
    assert_eq!(known(&state), expected);
    let other = Answer::Auth(signed_in(account("9", "Tobin")));
    tell(&mut state, other, START);
    assert_eq!(known(&state), [("Tobin".to_owned(), true)]);
}

#[test]
fn settings_shows_the_keys_after_the_first_sign_in_alone_and_only_from_the_account() {
    let sign_in = |state: &mut State, id: &str| {
        let account = Account {
            id: id.to_owned(),
            name: String::new(),
        };
        let signed_in = Auth::SignedIn {
            account,
            saved: true,
            refresh_at: None,
        };
        tell(state, Answer::Auth(signed_in), START);
        let view = state.settings();
        (view.section, view.sent_there)
    };
    let opened = || {
        let mut state = new();
        state.apply(Input::Settings(SettingsEvent::Opened), START);
        state
    };

    assert_eq!(sign_in(&mut new(), "1"), (Section::Account, 0));
    let mut elsewhere = opened();
    let look = SettingsEvent::Section(Section::Look);
    elsewhere.apply(Input::Settings(look), START);
    assert_eq!(sign_in(&mut elsewhere, "1"), (Section::Look, 0));

    let mut state = opened();
    assert_eq!(sign_in(&mut state, "1"), (Section::Keys, 1));
    // The same player again, then another.
    for id in ["1", "2"] {
        let out = Auth::SignedOut { reason: None };
        tell(&mut state, Answer::Auth(out), START);
        assert_eq!(sign_in(&mut state, id), (Section::Account, 1));
    }
}

#[test]
fn the_site_is_quiet_for_those_whose_sound_is_played_here_and_no_others() {
    let mut state = online();
    let mode = GameMode::Borderless;
    let ticket = opened(&mut state).unwrap();
    let both = || {
        let Answer::Socket(SocketEvent::Stamina(mut message)) = stamina(120, None) else {
            unreachable!()
        };
        let mut other = message[0].clone();
        other.account.id = "2".to_owned();
        message.insert(0, other);
        Answer::Socket(SocketEvent::Stamina(message))
    };
    // What was told since the last time.
    let claims = |state: &mut State| {
        let jobs = state.take_jobs().into_iter();
        let claims = jobs.filter_map(|(_, job)| match job {
            Job::Socket(SocketJob::Sounds(accounts)) => Some(accounts.join(" ")),
            _ => None,
        });
        claims.collect::<Vec<_>>()
    };
    tell(&mut state, Answer::Socket(SocketEvent::Open), START);
    assert!(claims(&mut state).is_empty());
    tell(&mut state, both(), START);
    tell(&mut state, both(), START + 1_000);
    assert_eq!(claims(&mut state), ["1 2"]);

    let seen = Input::Game(GameState::InFront { mode });
    state.apply(Input::Game(GameState::Behind), START + 2_000);
    state.apply(seen, START + 3_000);
    assert_eq!(claims(&mut state), ["", "1 2"]);

    let mut set = |change: fn(&mut Settings)| {
        change(&mut state.settings);
        state.tick(START + 4_000);
        claims(&mut state)
    };
    assert_eq!(set(|it| it.sound.chime = None), [""]);
    assert_eq!(set(|it| it.sound = SoundOptions::default()), ["1 2"]);
    assert_eq!(set(|it| it.sound.volume = 0), [""]);
    assert!(set(|it| it.alerts.stamina = false).is_empty());
    assert!(set(|it| it.sound.volume = 1).is_empty());
    assert_eq!(set(|it| it.alerts.stamina = true), ["1 2"]);
    assert_eq!(set(|it| it.characters[1].alerts = false), ["1"]);

    state.apply(Input::Sounds(false), START + 4_000);
    assert_eq!(claims(&mut state), [""]);
    state.apply(Input::Sounds(true), START + 4_000);
    assert_eq!(claims(&mut state), ["1"]);

    // Hidden, it goes on telling, unless the player wants nothing by then: the site's page must have the sounds.
    state.apply(Input::Hidden(true), START + 4_000);
    assert!(claims(&mut state).is_empty());
    state.settings.alerts.while_hidden = false;
    state.tick(START + 4_000);
    assert_eq!(claims(&mut state), [""]);
    assert!(!state.overlay(START + 4_000).visible);
    state.apply(Input::Hidden(false), START + 4_000);
    assert_eq!(claims(&mut state), ["1"]);

    lose(&mut state, ticket, Loss::Network, START + 5_000);
    state.tick(START + 15_000);
    tell(
        &mut state,
        Answer::Socket(SocketEvent::Open),
        START + 15_000,
    );
    assert!(claims(&mut state).is_empty());
    tell(&mut state, both(), START + 16_000);
    assert_eq!(claims(&mut state), ["1"]);
}

/// The search's page asks once, while the program starts: an early "none" would leave it without items.
#[test]
fn whoever_asks_for_the_items_before_they_were_read_waits_for_them() {
    let ask = |state: &mut State| {
        let (reply, answer) = tokio::sync::oneshot::channel();
        state.apply(Input::Command(Command::Items { reply }), START);
        answer
    };
    let mut state = online();
    let mut answer = ask(&mut state);
    assert!(answer.try_recv().is_err(), "nothing was read yet");
    tell(&mut state, Answer::StoredCatalogue(None), START);
    assert!(answer.try_recv().is_err(), "the site is being asked");
    let read = one_item(START);
    tell(&mut state, Answer::StoredCatalogue(Some(read)), START);
    assert_eq!(answer.try_recv().unwrap().unwrap().len(), 1);

    let mut state = online();
    tell(&mut state, Answer::StoredCatalogue(None), START);
    let mut answer = ask(&mut state);
    let (reply, _) = tokio::sync::oneshot::channel();
    state.apply(Input::Command(Command::SignOut { reply }), START);
    assert_eq!(answer.try_recv().unwrap(), Err(ReadFailure::SignedOut));
}

#[test]
fn another_key_is_in_use_once_it_is_written_and_the_other_stays_as_the_player_wrote_it() {
    let mut state = online();
    state.settings.hotkeys.interact = "The red button".to_owned();
    let choose = |state: &mut State, keys: &str, is_written| {
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        let (name, keys) = (HotkeyName::Lookup, keys.to_owned());
        state.apply(
            Input::Command(Command::SaveKey { name, keys, reply }),
            START,
        );
        assert!(answer.try_recv().is_err(), "it isn't written yet");
        tell(state, Answer::SettingsSaved(is_written), START);
        assert_eq!(answer.try_recv().unwrap().is_ok(), is_written);
    };
    choose(&mut state, "F10", false);
    assert_eq!(state.settings().hotkeys.lookup.keys, "F7");
    choose(&mut state, "F10", true);
    let HotkeysView {
        lookup, interact, ..
    } = state.settings().hotkeys;
    assert_eq!((lookup.keys.as_str(), lookup.unusable), ("F10", None));
    assert_eq!(interact.keys, "F8");
    assert_eq!(interact.unusable.as_deref(), Some("The red button"));
}

#[test]
fn a_change_that_could_not_be_saved_does_not_come_with_the_next() {
    let mut state = online();
    state.take_jobs();
    let mut save = |options: OptionsView| {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let save = Command::SaveSettings { options, reply };
        state.apply(Input::Command(save), START);
        answer
    };
    let options = Settings::default().options();
    let movement = Movement::Calm;
    let mut first = save(OptionsView {
        movement,
        ..options.clone()
    });
    let mut second = save(OptionsView {
        movement,
        log: true,
        ..options
    });
    let place = Place {
        x: 120.0,
        ..Place::default()
    };
    state.apply(Input::Placed(place), START);
    tell(&mut state, Answer::SettingsSaved(false), START);
    assert!(first.try_recv().unwrap().is_err());
    assert!(second.try_recv().unwrap().is_err());
    let jobs = state.take_jobs().into_iter();
    let mut written = jobs.filter_map(|(_, job)| match job {
        Job::SaveSettings(settings) => Some(settings.options()),
        _ => None,
    });
    let last = written.next_back().unwrap();
    assert_eq!((last.movement, last.log), (Movement::Fluid, false));
    assert_eq!(last.place, place);
}

#[test]
fn a_file_that_could_not_be_read_is_never_written_over() {
    let mut state = online();
    state.settings.is_unread = true;
    state.take_jobs();
    let options = OptionsView {
        movement: Movement::Calm,
        ..state.settings.options()
    };
    let (reply, mut answer) = tokio::sync::oneshot::channel();
    let save = Command::SaveSettings { options, reply };
    state.apply(Input::Command(save), START);
    assert!(answer.try_recv().unwrap().is_ok());
    assert_eq!(state.settings().options.movement, Movement::Calm);
    let jobs = state.take_jobs();
    assert!(
        !jobs
            .iter()
            .any(|(_, job)| matches!(job, Job::SaveSettings(_)))
    );
}

/// Another account on the same computer has its own, and finds its own again.
#[test]
fn a_pinned_plan_is_the_accounts_own_and_is_read_only_while_it_is_seen() {
    let mut state = online();
    let mut now = START;
    let mut pin = |state: &mut State, slug: &str| {
        let (reply, _) = tokio::sync::oneshot::channel();
        let slug = Some(slug.to_owned());
        state.apply(Input::Command(Command::PinPlan { slug, reply }), now);
        now += 1;
        tell(state, Answer::SettingsSaved(true), now);
    };
    let asked = |state: &mut State| {
        let jobs = state.take_jobs();
        jobs.into_iter().find_map(|(ticket, job)| match job {
            Job::Plan { slug } => Some((ticket, slug)),
            _ => None,
        })
    };
    pin(&mut state, "First00001");
    let follows = Job::Socket(SocketJob::Plan(Some("First00001".to_owned())));
    assert!(state.jobs.new.iter().any(|(_, job)| *job == follows));
    let (first, slug) = asked(&mut state).unwrap();
    assert_eq!(slug, "First00001");
    pin(&mut state, "Second0001");
    let (second, slug) = asked(&mut state).unwrap();
    assert_eq!(slug, "Second0001");
    let gone = || Answer::Plan(Ok(None));
    let of = |state: &State| state.plan().map(|plan| plan.view.state);
    state.apply(Input::Answer(first, gone()), START + 100);
    assert_eq!(of(&state), Some(PlanState::Loading));
    state.apply(Input::Answer(second, gone()), START + 100);
    assert_eq!(of(&state), Some(PlanState::Gone));

    state.apply(Input::Game(GameState::Behind), START + 200);
    state.tick(START + 10 * 60_000);
    assert_eq!(asked(&mut state), None);

    let (reply, _) = tokio::sync::oneshot::channel();
    state.apply(Input::Command(Command::SignOut { reply }), START + 300);
    assert_eq!(of(&state), None);
    let sign_in = |id: &str| {
        Answer::Auth(Auth::SignedIn {
            account: Account {
                id: id.to_owned(),
                name: String::new(),
            },
            saved: true,
            refresh_at: None,
        })
    };
    tell(&mut state, sign_in("2"), START + 400);
    assert_eq!(of(&state), None);
    tell(&mut state, sign_in("1"), START + 500);
    assert_eq!(state.plan().unwrap().view.slug, "Second0001");
}

/// Signed in as account 1, with "Rope" as the one item. "Mine000001" was made here for it, and "Other00001" for account 2.
fn with_made() -> State {
    let mut state = online();
    tell(
        &mut state,
        Answer::StoredCatalogue(Some(one_item(START))),
        START,
    );
    let made = [("1", "Mine000001"), ("2", "Other00001")];
    state.settings.made = made
        .map(|(account, slug)| Made {
            account: account.to_owned(),
            slug: slug.to_owned(),
        })
        .to_vec();
    state.take_jobs();
    state
}

type PlanAnswer = tokio::sync::oneshot::Receiver<Result<String, UiError>>;

/// The ticket, if it was sent.
fn wish(state: &mut State, wish: Wish, now: i64) -> (Option<Ticket>, PlanAnswer) {
    let (reply, answer) = tokio::sync::oneshot::channel();
    state.apply(Input::Command(Command::ChangePlan { wish, reply }), now);
    let sent = state.take_jobs().into_iter();
    let mut sent = sent.filter(|(_, job)| matches!(job, Job::ChangePlan { .. }));
    (sent.next().map(|(ticket, _)| ticket), answer)
}

fn of(item: &str, quantity: u32) -> crate::plan::Target {
    let item = item.to_owned();
    crate::plan::Target { item, quantity }
}

fn delete(slug: &str) -> Wish {
    let slug = slug.to_owned();
    Wish::Delete { slug }
}

/// Nobody signs the page that asks.
#[test]
fn a_plan_that_was_not_made_here_by_this_account_is_never_changed_or_deleted() {
    let mut state = with_made();
    for slug in ["Other00001", "Strange001", ""] {
        let target = of("1", 5);
        let slug = slug.to_owned();
        let set = Wish::Set {
            slug: slug.clone(),
            target,
        };
        for asked in [set, delete(&slug)] {
            let (sent, mut answer) = wish(&mut state, asked, START);
            assert!(sent.is_none(), "{slug}");
            assert!(answer.try_recv().unwrap().is_err());
        }
    }
    assert_eq!(state.lookup(START).made, ["Mine000001"]);
    assert!(wish(&mut state, delete("Mine000001"), START).0.is_some());
}

#[test]
fn plans_are_changed_one_at_a_time_a_few_a_minute_and_by_what_can_be() {
    let mut state = with_made();
    for target in [of("1", 0), of("1", 1_000_001), of("2", 5)] {
        assert!(wish(&mut state, Wish::Make(target), START).0.is_none());
    }
    let mut make = |now, is_answered: bool| {
        let (sent, _answer) = wish(&mut state, Wish::Make(of("1", 5)), now);
        if let Some(ticket) = sent.filter(|_| is_answered) {
            let refused = Err(NotChanged::Refused("No.".to_owned()));
            state.apply(Input::Answer(ticket, Answer::PlanChanged(refused)), now);
        }
        sent.is_some()
    };
    let sent = (0..12).filter(|_| make(START, true)).count();
    assert_eq!(sent, 10);
    assert!(make(START + 60_000, false));
    // Another Enter, before the answer.
    assert!(!make(START + 60_001, false));
}

#[test]
fn a_new_plan_is_the_accounts_that_asked_and_pinned_until_it_is_deleted() {
    let mut state = with_made();
    let (ticket, mut answer) = wish(&mut state, Wish::Make(of("1", 5)), START);
    state.signed_out(None);
    let done = |slug: &str| Answer::PlanChanged(Ok(Done::Told(slug.to_owned())));
    state.apply(Input::Answer(ticket.unwrap(), done("New0000001")), START);
    assert_eq!(answer.try_recv().unwrap().unwrap(), "New0000001");
    assert!(state.lookup(START).made.is_empty());
    let pinned = |state: &State| {
        let pin = state.newest_settings().pin_of("1");
        pin.map(|pin| pin.slug.clone())
    };
    assert_eq!(pinned(&state).as_deref(), Some("New0000001"));

    let made = state.newest_settings().made.clone();
    let mut state = online();
    state.settings.made = made;
    plan::pin(
        &mut state.settings.pins,
        "1",
        Some(Pin::new("1".to_owned(), "New0000001".to_owned())),
    );
    // It was deleted on the site before.
    let (ticket, mut answer) = wish(&mut state, delete("New0000001"), START);
    let gone = Answer::PlanChanged(Err(NotChanged::Gone));
    state.apply(Input::Answer(ticket.unwrap(), gone), START);
    assert!(answer.try_recv().unwrap().is_ok());
    assert_eq!(pinned(&state), None);
    assert_eq!(state.lookup(START).made, ["Mine000001"]);
}

#[test]
fn a_plan_found_after_a_lost_creation_is_pinned_but_never_changed_or_deleted() {
    let mut state = with_made();
    let (ticket, mut answer) = wish(&mut state, Wish::Make(of("1", 5)), START);
    let found = Ok(Done::Found("Found00001".to_owned()));
    state.apply(
        Input::Answer(ticket.unwrap(), Answer::PlanChanged(found)),
        START,
    );
    assert_eq!(answer.try_recv().unwrap().unwrap(), "Found00001");
    let pin = state.newest_settings().pin_of("1").unwrap();
    assert_eq!(pin.slug, "Found00001");
    assert_eq!(state.lookup(START).made, ["Mine000001"]);
    assert!(wish(&mut state, delete("Found00001"), START).0.is_none());
}

#[test]
fn a_plan_deleted_on_the_site_is_forgotten_at_once_and_stays_pinned_as_gone() {
    let gone = |state: &State| {
        assert!(state.lookup(START).made.is_empty());
        assert!(
            state
                .newest_settings()
                .made
                .iter()
                .all(|it| it.account != "1")
        );
    };
    let pinned = || {
        let mut state = with_made();
        let slug = Some("Mine000001".to_owned());
        let (reply, _) = tokio::sync::oneshot::channel();
        let pin = Command::PinPlan { slug, reply };
        state.apply(Input::Command(pin), START);
        tell(&mut state, Answer::SettingsSaved(true), START);
        state
    };
    let asked = |state: &mut State| {
        let mut jobs = state.take_jobs().into_iter();
        jobs.find(|(_, job)| matches!(job, Job::Plan { .. }))
    };
    let shows = |state: &State| state.plan().map(|plan| plan.view.state);

    // The program reads it.
    let mut state = pinned();
    let (ticket, _) = asked(&mut state).unwrap();
    state.apply(Input::Answer(ticket, Answer::Plan(Ok(None))), START);
    gone(&state);
    assert_eq!(shows(&state), Some(PlanState::Gone));

    // The search does, or a change finds out: the panel is to know too.
    let mut state = pinned();
    asked(&mut state);
    state.apply(Input::PlanGone("Mine000001".to_owned()), START);
    gone(&state);
    assert!(asked(&mut state).is_some());

    let mut state = pinned();
    let set = Wish::Set {
        slug: "Mine000001".to_owned(),
        target: of("1", 5),
    };
    let (ticket, mut answer) = wish(&mut state, set, START);
    let found = Answer::PlanChanged(Err(NotChanged::Gone));
    state.apply(Input::Answer(ticket.unwrap(), found), START);
    assert!(answer.try_recv().unwrap().is_err());
    gone(&state);
    assert!(state.plan().is_some());
}

fn click_sign_in(state: &mut State) -> oneshot::Receiver<Result<Option<Link>, UiError>> {
    let (reply, answer) = oneshot::channel();
    state.apply(Input::Command(Command::SignIn { reply }), START);
    answer
}

fn sign_in_jobs(state: &mut State) -> Vec<(Ticket, Job)> {
    let mut jobs = state.take_jobs();
    jobs.retain(|(_, job)| matches!(job, Job::SignIn | Job::EndSession));
    jobs
}

#[test]
fn a_second_click_opens_the_same_page_and_the_address_shows_only_without_a_browser() {
    let mut state = new();
    let mut first = click_sign_in(&mut state);
    let [(ticket, Job::SignIn)] = sign_in_jobs(&mut state)[..] else {
        panic!("no sign-in began");
    };
    // There is no page yet, and the first click opens it.
    assert_eq!(click_sign_in(&mut state).try_recv().unwrap().unwrap(), None);
    assert!(first.try_recv().is_err());

    let page = crate::auth::test_page();
    let link = Some(Link::SignIn(page.clone()));
    let waits = Answer::Auth(Auth::Waits(page.clone()));
    state.apply(Input::Answer(ticket, waits), START);
    assert_eq!(first.try_recv().unwrap().unwrap(), link);
    assert_eq!(click_sign_in(&mut state).try_recv().unwrap().unwrap(), link);
    assert_eq!(sign_in_jobs(&mut state), []);

    let address = |state: &State| match state.settings().account {
        AccountView::Approving { address } => address,
        other => panic!("{other:?}"),
    };
    assert_eq!(address(&state), None);
    state.apply(Input::BrowserOpened(false), START);
    assert_eq!(address(&state), Some(page.address()));
    state.apply(Input::BrowserOpened(true), START);
    assert_eq!(address(&state), None);
}

/// A cancelled sign-in that the server made a session of all the same signs nobody in.
#[test]
fn news_of_a_cancelled_sign_in_is_dropped() {
    let mut state = new();
    let mut opens = click_sign_in(&mut state);
    let ticket = state.sign_in_ticket.unwrap();
    let (reply, _) = oneshot::channel();
    state.apply(Input::Command(Command::SignOut { reply }), START);
    // The click hears that there is nothing to open.
    assert_eq!(opens.try_recv().unwrap().unwrap(), None);

    let signed_in = Auth::SignedIn {
        account: Account {
            id: "1".to_owned(),
            name: "Wrenna".to_owned(),
        },
        saved: true,
        refresh_at: None,
    };
    for auth in [
        Auth::Waits(crate::auth::test_page()),
        Auth::Exchanging,
        signed_in,
    ] {
        state.apply(Input::Answer(ticket, Answer::Auth(auth)), START);
        let account = state.settings().account;
        assert_eq!(account, AccountView::SignedOut { reason: None });
    }
}

#[test]
fn the_program_ends_once_an_unfinished_sign_in_has_and_stays_signed_in_otherwise() {
    let leave = |state: &mut State| {
        let (reply, answer) = oneshot::channel();
        state.apply(Input::Command(Command::Leave { reply }), START);
        answer
    };
    let mut signed_in = online();
    signed_in.take_jobs();
    assert!(leave(&mut signed_in).try_recv().is_ok());
    assert_eq!(sign_in_jobs(&mut signed_in), []);
    assert!(signed_in.is_signed_in());

    let mut state = new();
    let _opens = click_sign_in(&mut state);
    let ticket = state.sign_in_ticket.unwrap();
    state.apply(Input::Answer(ticket, Answer::Auth(Auth::Exchanging)), START);
    state.take_jobs();
    let mut left = leave(&mut state);
    assert_eq!(sign_in_jobs(&mut state), [(ticket, Job::EndSession)]);
    assert!(left.try_recv().is_err());
    state.apply(Input::Answer(ticket, Answer::Ended), START);
    assert!(left.try_recv().is_ok());
}
