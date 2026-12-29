//! When the overlay's window takes the mouse. It is as large as the game, and the page moves
//! the overlay within it, so it must never keep the game's clicks from the game.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::view::Corner;

/// Width and height of the overlay within its window, in logical pixels, until the player makes it wider.
pub const OVERLAY_SIZE: (f64, f64) = (360.0, 480.0);
/// Between the overlay and the edges of the game, in logical pixels. What its page shows keeps as much again clear inside.
const EDGE: f64 = 8.0;

/// How wide a panel can be, in logical pixels. The page has limits of its own within these.
const WIDTHS: std::ops::RangeInclusive<f64> = 200.0..=1000.0;
/// And how high the player can let it grow.
const HEIGHTS: std::ops::RangeInclusive<f64> = 50.0..=4000.0;

/// A page that says nothing for this long has stopped. It is asked to say something every 250 ms.
const SILENT: Duration = Duration::from_millis(1500);
/// So long after the overlay was given the keyboard, its page has heard of the press that did it.
const HEARS: Duration = Duration::from_millis(100);
/// No game is larger, in either direction.
const MOST: f64 = 32_768.0;
const MOST_RECTS: usize = 64;
/// How the page's pixels may differ from those of its monitor's scale: Windows can make text larger by itself.
const ZOOM: std::ops::RangeInclusive<f64> = 0.9..=2.4;

/// Where the overlay lies on the game.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Place {
    pub corner: Corner,
    /// How far from that corner, in logical pixels: 0 and 0 in it.
    pub x: f64,
    pub y: f64,
    /// How wide the player has its panel, in logical pixels. None: as the page has it by itself.
    pub wide: Option<f64>,
    /// How high its panel may grow, in logical pixels. None: as the page has it by itself.
    pub high: Option<f64>,
}

impl Place {
    pub fn is_sound(&self) -> bool {
        [self.x, self.y]
            .iter()
            .all(|from| (0.0..=MOST).contains(from))
            && self.wide.is_none_or(|wide| WIDTHS.contains(&wide))
            && self.high.is_none_or(|high| HEIGHTS.contains(&high))
    }

    /// The overlay's width and height, its panel's own room included.
    pub fn size(&self) -> (f64, f64) {
        let (wide, high) = OVERLAY_SIZE;
        (self.wide.map_or(wide, |panel| panel + 2.0 * EDGE), high)
    }

    /// The overlay's left and top in a game of this size, all in logical pixels. The page reckons the same
    /// (`startOf`), so that settings opens beside it. A game that got smaller has all of it.
    pub fn start(&self, (wide, high): (f64, f64)) -> (f64, f64) {
        let start = |far: bool, from: f64, size: f64, long: f64| {
            let from = EDGE + from.min((size - 2.0 * EDGE - long).max(0.0));
            let start = if far { size - from - long } else { from };
            // In a game smaller than the overlay.
            start.min(size - long).max(0.0)
        };
        let right = matches!(self.corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(self.corner, Corner::BottomLeft | Corner::BottomRight);
        let size = self.size();
        (
            start(right, self.x, wide, size.0),
            start(bottom, self.y, high, size.1),
        )
    }
}

/// How the overlay moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Movement {
    #[default]
    Fluid,
    Calm,
}

/// What the page says of itself, in its own pixels.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    /// The size of the page that all this is about. It differs from the window's while that has just been changed.
    pub wide: f64,
    pub high: f64,
    /// Where something is drawn that the mouse can use. Empty while the overlay is on its way.
    pub rects: Vec<Rect>,
    /// A button that was pressed on it is still down.
    pub held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub wide: f64,
    pub high: f64,
}

impl Area {
    /// All of it are numbers, and everything is within the page.
    pub fn is_sound(&self) -> bool {
        let within = |from: f64, long: f64, size: f64| {
            from >= 0.0 && long >= 0.0 && from + long <= size && size <= MOST
        };
        self.rects.len() <= MOST_RECTS
            && within(0.0, self.wide, MOST)
            && within(0.0, self.high, MOST)
            && self.rects.iter().all(|rect| {
                within(rect.x, rect.wide, self.wide) && within(rect.y, rect.high, self.high)
            })
    }

    /// The page's pixels in one of the window's, if this is about a window of that size.
    fn zoom(&self, size: (f64, f64), scale: f64) -> Option<f64> {
        let (x, y) = (size.0 / self.wide, size.1 / self.high);
        ((x / y - 1.0).abs() < 0.02 && ZOOM.contains(&(x / scale))).then_some(x)
    }

    fn holds(&self, (x, y): (f64, f64)) -> bool {
        self.rects.iter().any(|rect| {
            (rect.x..rect.x + rect.wide).contains(&x) && (rect.y..rect.y + rect.high).contains(&y)
        })
    }
}

/// What a look at the window finds.
#[derive(Debug, Clone, Copy)]
pub struct Sight {
    /// The player sees the overlay.
    pub shown: bool,
    /// And uses it: F8.
    pub used: bool,
    /// The mouse, in physical pixels from the window's corner. None if it isn't ours to look at.
    pub cursor: Option<(f64, f64)>,
    /// Of the window, in physical pixels.
    pub size: (f64, f64),
    pub scale: f64,
}

/// What the overlay may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shape {
    /// The player uses it, and its page answers: the mouse has to be looked at often, and the keys are the overlay's.
    pub used: bool,
    pub takes_mouse: bool,
    /// The page has stopped: the player no longer uses the overlay.
    pub gave_up: bool,
}

/// Decides that, from what the page says and for how long it has said nothing.
#[derive(Debug, Default)]
pub struct Stage {
    phase: Phase,
    /// None if the page never said, or can't go on. Then the mouse is the game's everywhere.
    heard: Option<(Area, Instant)>,
    /// When it last said that the button is up again.
    let_go: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Rest,
    Used(Instant),
    /// The page stopped meanwhile.
    GaveUp,
}

impl Stage {
    /// None: the page can't go on.
    pub fn hear(&mut self, area: Option<Area>, now: Instant) {
        let is_held = |area: &Area| area.held;
        let was_held = self.heard.as_ref().is_some_and(|(area, _)| is_held(area));
        if was_held && !area.as_ref().is_some_and(is_held) {
            self.let_go = Some(now);
        }
        self.heard = area.map(|area| (area, now));
    }

    /// Whether the press that gave the overlay the keyboard then may not be over. The page's word of a press can come after
    /// the keyboard does, and what it said before that is about another time.
    pub fn may_be_pressed(&self, focused: Instant, now: Instant) -> bool {
        let Some((area, heard_at)) = &self.heard else {
            return now.duration_since(focused) < HEARS;
        };
        if now.duration_since(focused.max(*heard_at)) >= SILENT {
            return false;
        }
        area.held || (self.let_go.is_none_or(|at| at < focused) && *heard_at < focused + HEARS)
    }

    /// The size of the page that it last spoke of.
    pub fn page_size(&self) -> Option<(f64, f64)> {
        self.heard.as_ref().map(|(area, _)| (area.wide, area.high))
    }

    /// Whether the page hasn't heard yet that its window has another size.
    pub fn is_stale(&self, size: (f64, f64), scale: f64) -> bool {
        let heard = self.heard.as_ref();
        heard.is_some_and(|(area, _)| area.zoom(size, scale).is_none())
    }

    pub fn look(&mut self, sight: Sight, now: Instant) -> Shape {
        let Some((area, heard_at)) = &self.heard else {
            self.phase = Phase::Rest;
            return Shape::default();
        };
        let is_silent = |since: Instant| now.duration_since(since.max(*heard_at)) >= SILENT;
        self.phase = match self.phase {
            _ if !sight.shown => Phase::Rest,
            Phase::Used(since) if sight.used && is_silent(since) => Phase::GaveUp,
            Phase::Rest if sight.used => Phase::Used(now),
            _ if !sight.used => Phase::Rest,
            same => same,
        };
        let is_on_it = || {
            let (Some(zoom), Some((x, y))) = (area.zoom(sight.size, sight.scale), sight.cursor)
            else {
                return false;
            };
            // The mouse may be ahead of what it drags.
            area.held || area.holds((x / zoom, y / zoom))
        };
        Shape {
            used: matches!(self.phase, Phase::Used(_)),
            takes_mouse: matches!(self.phase, Phase::Used(since) if !is_silent(since))
                && now.duration_since(*heard_at) < SILENT
                && is_on_it(),
            gave_up: self.phase == Phase::GaveUp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: (f64, f64) = (2880.0, 1620.0);
    const SCALE: f64 = 1.5;
    /// On the overlay below, and beside it.
    const ON: (f64, f64) = (150.0, 150.0);
    const BESIDE: (f64, f64) = (900.0, 900.0);

    fn area(size: (f64, f64)) -> Area {
        Area {
            wide: size.0,
            high: size.1,
            rects: vec![Rect {
                x: 16.0,
                y: 16.0,
                wide: 344.0,
                high: 200.0,
            }],
            held: false,
        }
    }

    fn whole() -> Area {
        area((1920.0, 1080.0))
    }

    fn sight(used: bool, cursor: (f64, f64)) -> Sight {
        Sight {
            shown: true,
            used,
            cursor: Some(cursor),
            size: GAME,
            scale: SCALE,
        }
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// At rest, and the page has said so.
    fn at_rest(now: Instant) -> Stage {
        let mut stage = Stage::default();
        stage.hear(Some(area(OVERLAY_SIZE)), now);
        assert_eq!(stage.look(sight(false, ON), now), Shape::default());
        stage
    }

    #[test]
    fn the_window_takes_the_mouse_only_over_what_the_page_says_is_drawn() {
        let now = Instant::now();
        let mut stage = at_rest(now);
        // What the page said is of a window of another size: the game's clicks are the game's.
        let begun = stage.look(sight(true, ON), now);
        assert!(begun.used && !begun.takes_mouse);

        stage.hear(Some(whole()), now);
        assert!(stage.look(sight(true, ON), now).takes_mouse);
        // (344 + 16) * 1.5 is its right edge.
        assert!(stage.look(sight(true, (539.0, 100.0)), now).takes_mouse);
        assert!(!stage.look(sight(true, (541.0, 100.0)), now).takes_mouse);
        assert!(!stage.look(sight(true, BESIDE), now).takes_mouse);
        let none = Sight {
            cursor: None,
            ..sight(true, ON)
        };
        assert!(!stage.look(none, now).takes_mouse);

        // It is being dragged, faster than it follows.
        let mut dragged = whole();
        (dragged.rects, dragged.held) = (vec![], true);
        stage.hear(Some(dragged.clone()), now);
        assert!(stage.look(sight(true, BESIDE), now).takes_mouse);
        // Let go of, it flies.
        dragged.held = false;
        stage.hear(Some(dragged), now);
        assert!(!stage.look(sight(true, BESIDE), now).takes_mouse);
    }

    #[test]
    fn the_game_gets_the_keyboard_back_once_the_press_is_over() {
        let start = Instant::now();
        let at = |passed: i64| start + ms((1000 + passed) as u64);
        let (mut held, free) = (whole(), whole());
        held.held = true;
        // Said just before the press, and heard just before the keyboard came or just after: it is no answer.
        for said in [-20, 20] {
            let mut stage = Stage::default();
            stage.hear(Some(free.clone()), at(said));
            assert!(stage.may_be_pressed(at(0), at(90)));
            stage.hear(Some(held.clone()), at(95));
            assert!(stage.may_be_pressed(at(0), at(1500)));
            stage.hear(Some(held.clone()), at(1500));
            // Let go of: at once.
            stage.hear(Some(free.clone()), at(1600));
            assert!(!stage.may_be_pressed(at(0), at(1600)));
            // Pressed again, and the keyboard is here before the page's word of it.
            assert!(stage.may_be_pressed(at(1700), at(1700)));
        }
        // The page's word came first, and the whole click was a short one.
        let mut stage = Stage::default();
        stage.hear(Some(held.clone()), at(0));
        assert!(stage.may_be_pressed(at(5), at(5)));
        stage.hear(Some(free.clone()), at(30));
        assert!(!stage.may_be_pressed(at(5), at(30)));
        // No press at all.
        stage.hear(Some(free), at(2150));
        assert!(!stage.may_be_pressed(at(2000), at(2150)));
        // It has stopped with the button down, or can't say.
        stage.hear(Some(held), at(3000));
        assert!(!stage.may_be_pressed(at(3000), at(4500)));
        stage.hear(None, at(5000));
        assert!(stage.may_be_pressed(at(5000), at(5050)));
        assert!(!stage.may_be_pressed(at(5000), at(5100)));
    }

    #[test]
    fn a_page_that_stops_gives_the_mouse_back_within_two_seconds() {
        let start = Instant::now();
        let mut held = whole();
        held.held = true;
        for said in [None, Some(whole()), Some(held)] {
            let mut stage = at_rest(start);
            let used_at = start + ms(60_000);
            stage.look(sight(true, ON), used_at);
            let mut last = used_at;
            if let Some(area) = said {
                last = used_at + ms(5000);
                for passed in (0..=5000).step_by(500) {
                    stage.hear(Some(area.clone()), used_at + ms(passed));
                    assert!(
                        stage
                            .look(sight(true, ON), used_at + ms(passed))
                            .takes_mouse
                    );
                }
            }
            let over = stage.look(sight(true, ON), last + ms(1999));
            let gave_up = Shape {
                gave_up: true,
                ..Shape::default()
            };
            assert_eq!(over, gave_up);
            // Also if it speaks again: only the player begins anew.
            stage.hear(Some(whole()), last + ms(2500));
            assert_eq!(stage.look(sight(true, ON), last + ms(2500)), gave_up);
            let after = stage.look(sight(false, ON), last + ms(2600));
            assert_eq!(after, Shape::default());
            stage.hear(Some(whole()), last + ms(2700));
            assert!(stage.look(sight(true, ON), last + ms(2700)).takes_mouse);
        }
    }

    #[test]
    fn the_mouse_is_the_games_once_the_overlay_is_not_used_or_cannot_say_where_it_is() {
        let now = Instant::now();
        let mut held = whole();
        held.held = true;
        let mut stage = at_rest(now);
        stage.hear(Some(held.clone()), now);
        assert!(stage.look(sight(true, ON), now).takes_mouse);
        // F8 again, with the button still down.
        assert_eq!(stage.look(sight(false, ON), now), Shape::default());
        // The game has gone: nobody sees it.
        let gone = Sight {
            shown: false,
            ..sight(true, ON)
        };
        assert_eq!(stage.look(gone, now), Shape::default());
        assert!(stage.look(sight(true, ON), now).takes_mouse);
        // The page can't go on.
        stage.hear(None, now);
        assert_eq!(stage.look(sight(true, ON), now), Shape::default());
    }

    #[test]
    fn what_a_page_says_must_be_numbers_within_itself() {
        assert!(whole().is_sound());
        let with = |change: fn(&mut Area)| {
            let mut area = whole();
            change(&mut area);
            area.is_sound()
        };
        assert!(!with(|area| area.wide = f64::NAN));
        assert!(!with(|area| area.high = f64::INFINITY));
        assert!(!with(|area| area.rects[0].x = f64::NAN));
        assert!(!with(|area| area.rects[0].x = -1.0));
        assert!(!with(|area| area.rects[0].wide = 1905.0));
        assert!(!with(|area| area.rects = vec![area.rects[0]; 65]));
        let place = |x, y| Place {
            corner: Corner::TopRight,
            x,
            y,
            wide: None,
            high: None,
        };
        assert!(place(0.0, 900.0).is_sound());
        assert!(!place(-1.0, 0.0).is_sound() && !place(0.0, f64::NAN).is_sound());
        let wide = |wide| Place {
            wide: Some(wide),
            ..Place::default()
        };
        assert!(wide(584.0).is_sound());
        assert!(!wide(0.0).is_sound() && !wide(5000.0).is_sound() && !wide(f64::NAN).is_sound());
        let high = |high| Place {
            high: Some(high),
            ..Place::default()
        };
        assert!(high(700.0).is_sound());
        assert!(!high(0.0).is_sound() && !high(9000.0).is_sound() && !high(f64::NAN).is_sound());
    }

    #[test]
    fn it_lies_at_its_side_and_all_of_it_in_the_game() {
        let place = |corner, x, y| Place {
            corner,
            x,
            y,
            wide: None,
            high: None,
        };
        let game = (1920.0, 1080.0);
        assert_eq!(Place::default().start(game), (8.0, 8.0));
        let low = place(Corner::BottomRight, 0.0, 0.0);
        assert_eq!(low.start(game), (1552.0, 592.0));
        let free = place(Corner::TopRight, 100.0, 50.0);
        assert_eq!(free.start(game), (1452.0, 58.0));
        // The game is smaller now.
        assert_eq!(free.start((400.0, 500.0)), (8.0, 12.0));
        assert_eq!(low.start((300.0, 400.0)), (0.0, 0.0));
        // Wider, its right edge stays at its side.
        let wide = Place {
            wide: Some(544.0),
            ..low
        };
        assert_eq!(wide.start(game), (1352.0, 592.0));
    }
}
