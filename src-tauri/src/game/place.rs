//! Where the overlay goes: over the game, or what stands in for it.

use rumterm_core::{GameMode, Place as Lies, Shape};

use super::monitors::Monitors;
use crate::platform::{ActualOverlay, Bounds, GameWindow, OverlayState, WindowId};

/// Where the game, or what stands in for it, was at the last look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub area: Bounds,
    /// How many of its pixels are one of the overlay's and the search's: Windows' own scale and the size that the player
    /// chose. All that is measured for those two goes by it.
    pub scale: f64,
    /// None when the primary monitor stands in.
    pub game: Option<WindowId>,
}

/// Where the game is, or what stands in for it. A minimised one is nowhere: Windows keeps its window far outside every
/// monitor.
pub(super) fn place_of(
    found: Option<&GameWindow>,
    monitors: &Monitors,
    size: u8,
    always_show: bool,
) -> Option<Place> {
    let (area, monitor, game) = match found {
        Some(game) if game.minimised => return None,
        Some(game) => (game.area, monitors.holding(game.area), Some(game.id)),
        None => {
            let monitor = monitors.primary.filter(|_| always_show)?;
            (monitor.area, Some(monitor), None)
        }
    };
    let scale = monitor.map_or(1.0, |monitor| monitor.scale);
    Some(Place {
        area,
        scale: scale * f64::from(size) / 100.0,
        game,
    })
}

pub(super) fn mode(area: Bounds, monitor: Option<Bounds>, exclusive: bool) -> GameMode {
    if exclusive {
        GameMode::Exclusive
    } else if monitor == Some(area) {
        GameMode::Borderless
    } else {
        GameMode::Windowed
    }
}

/// What the overlay's window is to be. Always as large as the game, so that F8 neither moves nor resizes it: its page
/// draws in a process of its own, a frame or more later, and what it drew before would show in the wrong place meanwhile.
/// If so large a window ever costs the game frames, cut it down at rest with `SetWindowRgn`, never resize it.
pub(super) fn window_for(place: Option<Place>, shape: Shape, now: Bounds) -> OverlayState {
    OverlayState {
        visible: place.is_some(),
        click_through: !shape.takes_mouse,
        // A hidden one stays as it is.
        bounds: place.map_or(now, |place| place.area),
    }
}

/// A hidden overlay is as wanted wherever it is.
pub(super) fn is_as_wanted(wanted: OverlayState, actual: ActualOverlay) -> bool {
    if wanted.visible {
        actual.topmost && actual.state == wanted
    } else {
        !actual.state.visible
    }
}

pub(super) fn size_of(area: Bounds) -> (f64, f64) {
    (f64::from(area.width), f64::from(area.height))
}

/// The size of the overlay itself, never larger than the game.
fn small(Place { area, scale, .. }: Place, lies: Lies) -> (f64, f64) {
    let (width, height) = size_of(area);
    let physical = |logical: f64| (logical * scale).round();
    let (wide, high) = lies.size();
    (physical(wide).min(width), physical(high).min(height))
}

/// The overlay's rectangle where it lies on the game, never outside that.
pub(super) fn placement(place: Place, lies: Lies) -> Bounds {
    let Place { area, scale, .. } = place;
    let size = size_of(area);
    let (left, top) = lies.start((size.0 / scale, size.1 / scale));
    let (width, height) = small(place, lies);
    Bounds {
        x: area.x + (left * scale).round().min(size.0 - width) as i32,
        y: area.y + (top * scale).round().min(size.1 - height) as i32,
        width: width as i32,
        height: height as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::super::monitors::Monitor;
    use super::*;

    #[test]
    fn a_minimised_game_is_nowhere_and_settings_still_has_a_monitor() {
        let monitor = |x, scale| Monitor {
            area: Bounds {
                x,
                y: 0,
                width: 1920,
                height: 1080,
            },
            scale,
        };
        let monitors = Monitors {
            all: vec![monitor(0, 1.0), monitor(1920, 1.5)],
            primary: Some(monitor(0, 1.0)),
        };
        let game = |area, minimised| GameWindow {
            id: WindowId(1),
            class: String::new(),
            title: String::new(),
            area,
            minimised,
            style: 0,
            ex_style: 0,
        };
        let on_second = monitor(1920, 1.5).area;
        let place = |game: &GameWindow| place_of(Some(game), &monitors, 100, false);
        let found = place(&game(on_second, false)).unwrap();
        assert_eq!((found.area, found.scale), (on_second, 1.5));
        // Where Windows puts it.
        let away = Bounds {
            x: -32_000,
            y: -32_000,
            width: 0,
            height: 0,
        };
        assert_eq!(place(&game(away, true)), None);

        assert_eq!(monitors.nearest(on_second), Some(monitor(1920, 1.5)));
        assert_eq!(monitors.nearest(away), monitors.primary);
    }

    #[test]
    fn f8_changes_nothing_of_the_window_until_the_mouse_is_on_the_overlay_and_then_only_that() {
        let area = Bounds {
            x: 100,
            y: 50,
            width: 2560,
            height: 1440,
        };
        let place = Some(Place {
            area,
            scale: 1.5,
            game: Some(WindowId(1)),
        });
        let window = |used, takes_mouse| {
            let shape = Shape {
                used,
                takes_mouse,
                gave_up: false,
            };
            window_for(place, shape, area)
        };
        let at_rest = window(false, false);
        assert_eq!((at_rest.bounds, at_rest.click_through), (area, true));
        assert_eq!(window(true, false), at_rest);
        let on_it = OverlayState {
            click_through: false,
            ..at_rest
        };
        assert_eq!(window(true, true), on_it);
        // Nor does it move as it is hidden.
        assert_eq!(window_for(None, Shape::default(), area).bounds, area);
    }
}
