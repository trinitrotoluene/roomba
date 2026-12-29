use super::*;

const START: i64 = 1_800_000_000_000;

const PLAYING: Around = Around {
    game_runs: true,
    out_of_date: false,
    settings_open: false,
    about_open: false,
    bell_shown: true,
};
const CLOSED: Around = Around {
    game_runs: false,
    bell_shown: false,
    ..PLAYING
};
const IN_ABOUT: Around = Around {
    settings_open: true,
    about_open: true,
    ..PLAYING
};

/// The rules with a time of their own, and the jobs they start.
struct Run {
    updates: Updates,
    notes: Notes,
    now: i64,
    ticket: u64,
    random: Random,
}

impl Run {
    fn new(own: &str, notes: Notes) -> Self {
        let mut notes = notes;
        Self {
            updates: Updates::new(Setup::On, own, &mut notes, None, START),
            notes,
            now: START,
            ticket: 0,
            random: Random::new(START),
        }
    }

    /// The job that is started after so long, if one is.
    fn after(&mut self, wait: i64, around: Around) -> Option<Job> {
        self.now += wait;
        let mut started = None;
        self.updates
            .go_on(self.now, around, &mut self.notes, |job| {
                self.ticket += 1;
                started = Some(job);
                Ticket(self.ticket)
            });
        started
    }

    fn hear(&mut self, news: UpdateNews) {
        let ticket = Ticket(self.ticket);
        let random = &mut self.random;
        self.updates
            .hear(ticket, news, &mut self.notes, self.now, random);
    }

    fn wish(&mut self, wish: UpdateWish) {
        self.updates.wish(wish, self.now);
    }

    fn state(&self, around: Around) -> UpdateState {
        self.updates.view(around, &self.notes).state
    }

    fn is_marked(&self) -> bool {
        self.updates.is_marked(&self.notes)
    }

    /// Has looked, and heard of this version.
    fn found(version: &str, important: bool) -> Self {
        let mut run = Self::new("1.2.0", Notes::default());
        assert_eq!(run.after(MINUTE, PLAYING), Some(Job::LookForUpdate(None)));
        run.hear(latest(version, important));
        run
    }
}

fn release(version: &str, important: bool) -> Release {
    Release {
        version: Version::parse(version).unwrap(),
        address: Url::parse("https://example.com/x.exe").unwrap(),
        signature: String::new(),
        important,
    }
}

fn latest(version: &str, important: bool) -> UpdateNews {
    UpdateNews::Looked(Ok(Some(release(version, important))))
}

#[test]
fn it_looks_a_minute_after_the_start_and_then_daily_whether_the_game_runs_or_not() {
    let mut run = Run::new("1.2.0", Notes::default());
    assert_eq!(run.after(MINUTE - 1, CLOSED), None);
    assert!(run.after(1, CLOSED).is_some());
    assert_eq!(run.updates.deadline(), None, "it waits for an answer");
    run.hear(UpdateNews::Looked(Ok(None)));

    assert_eq!(run.after(DAY - SPREAD - 1, PLAYING), None);
    assert!(run.after(2 * SPREAD + 1, PLAYING).is_some());
    run.hear(UpdateNews::Looked(Err(Unreachable)));
    // Nobody asked, so nobody is told.
    assert_eq!(run.state(CLOSED), UpdateState::Newest { works: true });
    assert_eq!(run.updates.deadline(), Some(run.now + HOUR));

    run.updates.clock_changed(START - 10 * DAY);
    assert!(run.updates.deadline() < Some(START - 8 * DAY));
}

#[test]
fn nothing_is_brought_or_installed_without_a_click_however_long_the_game_is_closed() {
    let mut run = Run::found("1.3.0", true);
    for _ in 0..100 {
        let job = run.after(HOUR, CLOSED);
        assert!(matches!(job, None | Some(Job::LookForUpdate(_))), "{job:?}");
        if job.is_some() {
            run.hear(latest("1.3.0", true));
        }
    }
    assert!(run.updates.noted(CLOSED).is_none());
}

#[test]
fn a_click_during_the_game_waits_until_it_is_closed_and_can_be_taken_back() {
    let mut run = Run::found("1.3.0", false);
    let found = |at_once| UpdateState::Found {
        version: "1.3.0".to_owned(),
        reason: UpdateReason::Ordinary,
        at_once,
    };
    assert_eq!(run.state(PLAYING), found(false));
    run.wish(UpdateWish::Install);
    assert_eq!(run.after(HOUR, PLAYING), None);
    let version = "1.3.0".to_owned();
    assert_eq!(run.state(PLAYING), UpdateState::Waiting { version });
    run.wish(UpdateWish::Cancel);
    assert_eq!(run.after(HOUR, CLOSED), None);
    assert_eq!(run.state(CLOSED), found(true));

    run.wish(UpdateWish::Install);
    let download = Job::DownloadUpdate(release("1.3.0", false));
    assert_eq!(run.after(0, CLOSED), Some(download));
    run.hear(UpdateNews::Percent(40));
    // The game is back before all of it is here.
    run.hear(UpdateNews::Downloaded(Ok(())));
    run.after(0, PLAYING);
    assert!(run.updates.noted(PLAYING).is_none());
    assert_eq!(run.notes.trying, None);
    run.after(HOUR, CLOSED);
    assert!(run.notes.trying.is_some(), "it is written down first");
    let install = Job::InstallUpdate {
        release: release("1.3.0", false),
        quietly: false,
    };
    assert_eq!(run.updates.noted(CLOSED), Some(install));
    assert!(run.updates.noted(CLOSED).is_none(), "only once");
}

#[test]
fn a_version_that_no_longer_works_looks_at_once_and_may_be_replaced_during_the_game() {
    let dead = Around {
        out_of_date: true,
        ..PLAYING
    };
    let mut run = Run::new("1.2.0", Notes::default());
    assert!(run.after(1, dead).is_some());
    run.hear(UpdateNews::Looked(Ok(None)));
    assert_eq!(run.state(dead), UpdateState::Newest { works: false });
    assert_eq!(run.after(HOUR - 1, dead), None);
    assert!(run.after(1, dead).is_some());
    run.hear(latest("1.3.0", false));

    assert_eq!(run.after(DAY / 2, dead), None, "not without a click");
    assert_eq!(run.updates.way_out(), WayOut::Settings);
    run.wish(UpdateWish::Install);
    assert!(matches!(run.after(0, dead), Some(Job::DownloadUpdate(_))));
    assert_eq!(run.updates.way_out(), WayOut::UnderWay);
    run.hear(UpdateNews::Downloaded(Ok(())));
    run.after(0, dead);
    let job = run.updates.noted(dead);
    assert!(matches!(
        job,
        Some(Job::InstallUpdate { quietly: true, .. })
    ));
}

#[test]
fn an_older_version_or_the_same_is_none() {
    for version in ["1.1.9", "1.2.0", "1.2.0-beta.1", "0.99.0"] {
        let run = Run::found(version, true);
        assert_eq!(run.state(CLOSED), UpdateState::Newest { works: true });
        assert!(!run.is_marked(), "{version}");
    }
}

#[test]
fn the_mark_goes_with_a_look_at_about_and_comes_back_for_the_next_version_alone() {
    let mut run = Run::found("1.3.0", false);
    assert!(run.is_marked());
    run.after(0, IN_ABOUT);
    assert!(!run.is_marked());
    let mut run = Run::new("1.2.0", run.notes);
    run.after(MINUTE, PLAYING);
    run.hear(latest("1.3.0", false));
    assert!(!run.is_marked(), "nor after a restart");
    run.after(2 * DAY, PLAYING);
    run.hear(latest("1.3.1", false));
    assert!(run.is_marked());
}

#[test]
fn a_security_update_tells_of_itself_once() {
    let mut run = Run::found("1.3.0", true);
    run.after(0, CLOSED);
    assert!(run.updates.notice("F8").is_none(), "nobody would see it");
    run.after(HOUR, PLAYING);
    let notice = run.updates.notice("F8").unwrap();
    let body = "Press F8, then the gear, to update to 1.3.0.";
    assert_eq!(notice.body.as_deref(), Some(body));
    let at_ms = notice.at_ms;
    run.updates.dismiss(&[Seen {
        id: notice.id,
        at_ms,
    }]);
    run.after(0, PLAYING);
    assert!(run.updates.notice("F8").is_none());

    let mut run = Run::found("1.3.0", false);
    run.after(0, PLAYING);
    assert!(
        run.updates.notice("F8").is_none(),
        "an ordinary one doesn't"
    );
}

#[test]
fn a_failure_says_why_and_the_next_click_tries_again() {
    let mut run = Run::found("1.3.0", false);
    run.wish(UpdateWish::Install);
    run.after(0, CLOSED);
    run.hear(UpdateNews::Downloaded(Err(UpdateFailure::NotOurs)));
    let failed = |why| UpdateState::Failed {
        version: "1.3.0".to_owned(),
        why,
    };
    assert_eq!(run.state(CLOSED), failed(UpdateFailure::NotOurs));
    assert_eq!(run.after(HOUR, CLOSED), None, "not by itself");
    run.wish(UpdateWish::Install);
    assert!(run.after(0, CLOSED).is_some());

    // The installer ran, and this is still the old version.
    let mut notes = run.notes;
    notes.trying = Some(Trying {
        version: "1.3.0".to_owned(),
        reopen: true,
    });
    let mut run = Run::new("1.2.0", notes);
    assert_eq!(run.notes.trying, None);
    assert_eq!(run.state(CLOSED), failed(UpdateFailure::NotInstalled));
    assert!(run.is_marked());
    // It doesn't know the release any more, and looks first.
    run.wish(UpdateWish::Install);
    assert!(matches!(run.after(0, CLOSED), Some(Job::LookForUpdate(_))));
    assert_eq!(run.state(CLOSED), UpdateState::Looking);
    run.hear(latest("1.3.0", false));
    assert!(matches!(run.after(0, CLOSED), Some(Job::DownloadUpdate(_))));

    run.wish(UpdateWish::Cancel);
    run.wish(UpdateWish::Look);
    run.after(0, CLOSED);
    run.hear(UpdateNews::Looked(Err(Unreachable)));
    assert_eq!(run.state(CLOSED), UpdateState::LookFailed);
}

#[test]
fn what_is_new_is_marked_after_an_update_until_about_was_opened_and_not_at_the_first_start() {
    // A version whose news the program has.
    let headings = news::CHANGES.lines();
    let own = headings
        .filter_map(|line| line.strip_prefix("## "))
        .next()
        .unwrap();
    assert!(!Run::new(own, Notes::default()).is_marked());
    let read = "0.0.1".to_owned();
    let mut run = Run::new(
        own,
        Notes {
            read,
            ..Notes::default()
        },
    );
    assert!(run.is_marked());
    run.after(0, IN_ABOUT);
    assert!(!Run::new(own, run.notes).is_marked());
}

#[test]
fn without_a_key_nothing_is_asked() {
    let mut run = Run::new("1.2.0", Notes::default());
    run.updates = Updates::new(Setup::NoKey, "1.2.0", &mut run.notes, None, START);
    run.wish(UpdateWish::Install);
    assert_eq!(run.after(2 * DAY, CLOSED), None);
    assert_eq!(run.updates.deadline(), None);
    assert_eq!(run.state(CLOSED), UpdateState::NotSetUp);
}

#[test]
fn the_owner_can_try_a_release_before_the_others_and_then_goes_with_them_again() {
    let next = |own| {
        let mut notes = Notes::default();
        let mut updates = Updates::new(Setup::On, own, &mut notes, Some("1.3.0"), START);
        let mut asked = None;
        updates.go_on(START + MINUTE, CLOSED, &mut notes, |job| {
            asked = Some(job);
            Ticket(1)
        });
        asked
    };
    let tried = Some(Version::new(1, 3, 0));
    assert_eq!(next("1.2.0"), Some(Job::LookForUpdate(tried)));
    assert_eq!(next("1.3.0"), Some(Job::LookForUpdate(None)));
}
