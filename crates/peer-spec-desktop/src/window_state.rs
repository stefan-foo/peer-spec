//! Main window geometry across launches (D25): size, position and maximized state, stored in
//! `window-state.json` under the data directory, never in the web engine's profile, so each data
//! directory remembers its own window.
//!
//! The geometry is cosmetic. A missing file means a first launch and uses the default placement; a
//! file that cannot be read or parsed is ignored the same way and replaced when the window closes,
//! because refusing to start over window geometry would be worse than losing it. The saved
//! rectangle is clamped to the monitors present at launch ([`placement`]), so a window left on a
//! disconnected monitor or saved at a larger size reopens fully visible.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager as _, PhysicalPosition, PhysicalSize, Window, WindowEvent};

use crate::app_windows::MAIN;
use crate::state::LaunchedWorkbench;

const FILE_NAME: &str = "window-state.json";

/// The main window's geometry in physical pixels. `x`, `y` and the size describe the window as
/// restored (not maximized), so a maximized window returns to its normal rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// A monitor's usable area in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Converts saved physical geometry to points for a destination monitor's scale.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn logical_geometry(area: Area, scale: f64) -> ((f64, f64), (f64, f64)) {
    (
        (f64::from(area.x) / scale, f64::from(area.y) / scale),
        (
            f64::from(area.width) / scale,
            f64::from(area.height) / scale,
        ),
    )
}

impl Area {
    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    fn overlap(self, other: Self) -> i64 {
        let width = self.right().min(other.right()) - i64::from(self.x.max(other.x));
        let height = self.bottom().min(other.bottom()) - i64::from(self.y.max(other.y));
        width.max(0) * height.max(0)
    }
}

/// The rectangle to open the window at: `saved`, moved onto the monitor it overlaps most (the
/// first monitor when it overlaps none) and clamped to that monitor's area. Returns the monitor's
/// index too, so the host can apply the rectangle using that monitor's scale. `None` without
/// monitors, which leaves the default placement.
pub(crate) fn placement(saved: WindowState, monitors: &[Area]) -> Option<(Area, usize)> {
    let wanted = Area {
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
    };
    let (index, monitor) = monitors
        .iter()
        .copied()
        .enumerate()
        .max_by_key(|(_, monitor)| monitor.overlap(wanted))
        .filter(|(_, monitor)| monitor.overlap(wanted) > 0)
        .or_else(|| monitors.first().copied().map(|monitor| (0, monitor)))?;
    let width = wanted.width.min(monitor.width);
    let height = wanted.height.min(monitor.height);
    let (x, y) = if monitor.overlap(wanted) > 0 {
        (
            i64::from(wanted.x).clamp(i64::from(monitor.x), monitor.right() - i64::from(width)),
            i64::from(wanted.y).clamp(i64::from(monitor.y), monitor.bottom() - i64::from(height)),
        )
    } else {
        // Its monitor is gone: center on the first one.
        (
            i64::from(monitor.x) + i64::from(monitor.width - width) / 2,
            i64::from(monitor.y) + i64::from(monitor.height - height) / 2,
        )
    };
    Some((
        Area {
            // Both lie inside the monitor, whose coordinates are `i32`.
            x: i32::try_from(x).ok()?,
            y: i32::try_from(y).ok()?,
            width,
            height,
        },
        index,
    ))
}

fn path(data_directory: &Path) -> PathBuf {
    data_directory.join(FILE_NAME)
}

/// The saved state of `data_directory`, or `None` on a first launch or when the file is unusable.
pub(crate) fn load(data_directory: &Path) -> Option<WindowState> {
    let bytes = std::fs::read(path(data_directory)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save(data_directory: &Path, state: WindowState) -> std::io::Result<()> {
    let target = path(data_directory);
    let staged = target.with_extension("json.tmp");
    std::fs::write(&staged, serde_json::to_vec_pretty(&state)?)?;
    std::fs::rename(staged, target)
}

/// The last restored (not maximized) rectangle of the main window, kept while the window lives
/// and written when it closes.
#[derive(Default)]
pub(crate) struct WindowStateTracker {
    restored: Mutex<Option<Area>>,
}

impl WindowStateTracker {
    /// Starts from the rectangle the window was opened at.
    pub(crate) fn starting_at(area: Option<Area>) -> Self {
        Self {
            restored: Mutex::new(area),
        }
    }

    fn remember(&self, area: Area) {
        *self
            .restored
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(area);
    }

    fn restored(&self) -> Option<Area> {
        *self
            .restored
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The window's current rectangle, or `None` when the runtime cannot report it.
fn current_area(window: &Window) -> Option<Area> {
    let PhysicalPosition { x, y } = window.outer_position().ok()?;
    let PhysicalSize { width, height } = window.inner_size().ok()?;
    Some(Area {
        x,
        y,
        width,
        height,
    })
}

/// Follows the main window's moves and resizes, and saves its geometry when it is asked to close.
/// Other windows and the data directory of a refused launch are ignored.
pub(crate) fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    let tracker = window.state::<WindowStateTracker>();
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            let normal = !window.is_maximized().unwrap_or(false)
                && !window.is_minimized().unwrap_or(false)
                && !window.is_fullscreen().unwrap_or(false);
            if let Some(area) = current_area(window).filter(|_| normal) {
                tracker.remember(area);
            }
        }
        WindowEvent::CloseRequested { .. } => save_geometry(window),
        _ => {}
    }
}

/// Saves the main window's geometry when the application is asked to exit while the window is
/// still open: menu Quit and `quit_application` (`AppHandle::exit`) and Cmd+Q close no window
/// first. After the main window has closed (and saved on `CloseRequested`) it no longer exists,
/// so nothing is written twice.
pub(crate) fn on_exit_requested(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        save_geometry(&window.as_ref().window());
    }
}

/// Writes the main window's last restored rectangle and maximized state for the opened data
/// directory; nothing for a refused launch.
fn save_geometry(window: &Window) {
    let Some(data_directory) = window.state::<LaunchedWorkbench>().opened_data_directory() else {
        return;
    };
    let tracker = window.state::<WindowStateTracker>();
    let Some(area) = tracker.restored().or_else(|| current_area(window)) else {
        return;
    };
    let state = WindowState {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
        maximized: window.is_maximized().unwrap_or(false),
    };
    if let Err(error) = save(&data_directory, state) {
        crate::log::warning(
            "desktop.window",
            format_args!("could not save the window state: {error}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    const RIGHT: Area = Area {
        x: 1920,
        y: 0,
        width: 1280,
        height: 1024,
    };

    fn state(x: i32, y: i32, width: u32, height: u32) -> WindowState {
        WindowState {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_visible_window_keeps_its_rectangle() {
        assert_eq!(
            placement(state(100, 80, 1200, 800), &[LEFT]),
            Some((area(100, 80, 1200, 800), 0))
        );
    }

    #[test]
    fn a_window_on_a_second_monitor_stays_there() {
        assert_eq!(
            placement(state(2000, 50, 1000, 700), &[LEFT, RIGHT]),
            Some((area(2000, 50, 1000, 700), 1))
        );
    }

    #[test]
    fn retina_placement_uses_the_destination_monitor_scale() {
        let (placed, monitor) = placement(
            state(-2400, 100, 2400, 1600),
            &[LEFT, area(-3000, 0, 3000, 2000)],
        )
        .unwrap();
        assert_eq!(monitor, 1);
        assert_eq!(
            logical_geometry(placed, 2.0),
            ((-1200.0, 50.0), (1200.0, 800.0))
        );
        assert_eq!(
            logical_geometry(placed, 1.0),
            ((-2400.0, 100.0), (2400.0, 1600.0))
        );
    }

    #[test]
    fn a_window_partly_off_screen_is_moved_inside() {
        assert_eq!(
            placement(state(1500, 900, 1200, 800), &[LEFT]),
            Some((area(720, 240, 1200, 800), 0))
        );
    }

    #[test]
    fn a_window_larger_than_its_monitor_shrinks_to_it() {
        assert_eq!(
            placement(state(-200, -100, 3000, 2000), &[LEFT]),
            Some((area(0, 0, 1920, 1040), 0))
        );
    }

    #[test]
    fn a_window_on_a_missing_monitor_is_centered_on_the_first() {
        assert_eq!(
            placement(state(5000, 3000, 1200, 800), &[LEFT]),
            Some((area(360, 120, 1200, 800), 0))
        );
    }

    #[test]
    fn without_monitors_the_default_placement_stays() {
        assert_eq!(placement(state(0, 0, 100, 100), &[]), None);
    }

    #[test]
    fn saved_state_round_trips_and_a_missing_or_damaged_file_is_none() {
        let directory =
            std::env::temp_dir().join(format!("peerspec-window-state-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("a temporary directory");
        assert_eq!(load(&directory), None);
        let saved = WindowState {
            maximized: true,
            ..state(10, 20, 900, 600)
        };
        save(&directory, saved).expect("the state saves");
        assert_eq!(load(&directory), Some(saved));
        std::fs::write(path(&directory), b"not json").expect("the file is writable");
        assert_eq!(load(&directory), None);
        std::fs::remove_dir_all(&directory).expect("the temporary directory is removed");
    }
}
