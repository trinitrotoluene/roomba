//! The computer's monitors.

use tauri::AppHandle;

use crate::platform::Bounds;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub area: Bounds,
    pub scale: f64,
}

impl From<&tauri::Monitor> for Monitor {
    fn from(monitor: &tauri::Monitor) -> Self {
        Self {
            area: Bounds {
                x: monitor.position().x,
                y: monitor.position().y,
                width: monitor.size().width as i32,
                height: monitor.size().height as i32,
            },
            scale: monitor.scale_factor(),
        }
    }
}

pub struct Monitors {
    pub all: Vec<Monitor>,
    pub primary: Option<Monitor>,
}

impl Monitors {
    /// Empty while Windows rearranges them, or when it can't tell.
    pub fn read(app: &AppHandle) -> Self {
        let all = app.available_monitors().unwrap_or_default();
        let primary = app.primary_monitor().ok().flatten();
        Self {
            all: all.iter().map(Monitor::from).collect(),
            primary: primary.as_ref().map(Monitor::from),
        }
    }

    /// The monitor that the middle of the area is on.
    pub fn holding(&self, area: Bounds) -> Option<Monitor> {
        let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
        let holds = |monitor: &&Monitor| {
            let area = monitor.area;
            (area.x..area.x + area.width).contains(&x)
                && (area.y..area.y + area.height).contains(&y)
        };
        self.all.iter().find(holds).copied()
    }

    /// The same, or another where a window can be seen. None: there is none, or Windows can't tell.
    pub fn nearest(&self, area: Bounds) -> Option<Monitor> {
        let any = || self.primary.or_else(|| self.all.first().copied());
        self.holding(area).or_else(any)
    }
}
