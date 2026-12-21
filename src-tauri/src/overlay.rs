//! The overlay: a small pill above other apps while a note is recording and
//! Porridge isn't in front. It opens up to show the live transcript. It sticks
//! to the left or right side of the screen: dragging it picks the side and the
//! height, and it slides to the edge when let go.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::{Db, Recorder};
use crate::panel::{self, Frame};
use crate::settings::Settings;

pub const WINDOW: &str = "overlay";
const PILL: Size = (118.0, 40.0);
const OPEN: Size = (340.0, 320.0);
const CORNER: f64 = 20.0;
/// The gap to the side it sticks to.
const GAP: f64 = 6.0;
/// Which side it was last on, in the settings table.
const PLACE_KEY: &str = "overlay_place";

type Size = (f64, f64);
type Point = (f64, f64);

/// A monitor's usable area, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Area {
    fn contains(&self, (x, y): Point) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn centre(&self) -> Point {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Default)]
pub struct Overlay {
    main_in_front: AtomicBool,
    /// Where the pill is; `None` until it's first shown.
    dock: Mutex<Option<Dock>>,
    /// One show or hide at a time.
    syncing: Mutex<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Left,
    Right,
}

/// The side it sticks to, and the pill's height on it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Dock {
    side: Side,
    /// The pill's top.
    y: f64,
    /// A point on the screen it's on, to find that screen again.
    screen: Point,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the overlay should be on screen.
fn wanted(turned_on: bool, recording: bool, main_in_front: bool) -> bool {
    turned_on && recording && !main_in_front
}

impl Dock {
    /// On the right, halfway down: clear of the call's controls.
    fn start(a: Area) -> Self {
        Self {
            side: Side::Right,
            y: a.y + (a.h - PILL.1) / 2.0,
            screen: a.centre(),
        }
    }

    /// Where it goes when let go at `f`: the nearer side, at that height.
    fn nearest(f: Frame, areas: &[Area]) -> Option<Self> {
        let centre = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        let a = area_for(centre, areas)?;
        Some(Self {
            side: if centre.0 < a.centre().0 {
                Side::Left
            } else {
                Side::Right
            },
            y: f.y,
            screen: a.centre(),
        })
    }

    /// The window's place on screen, moved up if it would run off the bottom.
    fn frame(self, (w, h): Size, areas: &[Area]) -> Option<Frame> {
        let a = area_for(self.screen, areas)?;
        let x = match self.side {
            Side::Left => a.x + GAP,
            Side::Right => a.x + a.w - GAP - w,
        };
        let y = self.y.min(a.y + a.h - GAP - h).max(a.y + GAP);
        Some(Frame { x, y, w, h })
    }
}

/// The screen `p` is on, or else the first (that one was unplugged).
fn area_for(p: Point, areas: &[Area]) -> Option<Area> {
    areas
        .iter()
        .find(|a| a.contains(p))
        .or(areas.first())
        .copied()
}

fn areas<R: Runtime>(app: &AppHandle<R>) -> Vec<Area> {
    let area = |m: &tauri::Monitor| {
        let r = m.work_area();
        let (p, s) = (
            r.position.to_logical::<f64>(m.scale_factor()),
            r.size.to_logical::<f64>(m.scale_factor()),
        );
        Area {
            x: p.x,
            y: p.y,
            w: s.width,
            h: s.height,
        }
    };
    // The primary screen first, as the fallback.
    let primary = app.primary_monitor().ok().flatten();
    let all = app.available_monitors().unwrap_or_default();
    primary.iter().chain(all.iter()).map(area).collect()
}

pub fn turned_on<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.state::<Db>()
        .run(|s| Ok(Settings::load(s).unwrap_or_default()))
        .unwrap_or_default()
        .transcription
        .show_overlay
}

/// A recording started: Porridge gets out of the way, leaving the overlay.
/// The app is hidden rather than its window minimized, so the keyboard goes
/// back to the call. With the overlay off, the window stays.
pub fn step_aside<R: Runtime>(app: &AppHandle<R>) {
    if turned_on(app) {
        app.state::<Overlay>()
            .main_in_front
            .store(false, Ordering::Relaxed);
        #[cfg(target_os = "macos")]
        let _ = app.hide();
        #[cfg(not(target_os = "macos"))]
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.minimize();
        }
    }
    sync(app);
}

/// Shows or hides the overlay to match what's going on. Safe to call often
/// and from anywhere: the work happens on its own thread.
pub fn sync<R: Runtime>(app: &AppHandle<R>) {
    // Still starting up: nothing is recording yet.
    if app.try_state::<Recorder>().is_none() || app.try_state::<Db>().is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Overlay>();
        let _one = lock(&state.syncing);
        let recording = app.state::<Recorder>().active.load(Ordering::Relaxed);
        let on = turned_on(&app);
        let built = app.get_webview_window(WINDOW).is_some();
        if wanted(on, recording, state.main_in_front.load(Ordering::Relaxed)) {
            if built {
                panel::show(&app, WINDOW);
            } else {
                build(&app);
            }
        } else if built {
            // Kept while recording, so it comes back at once with its lines.
            if recording {
                panel::hide(&app, WINDOW);
            } else {
                panel::close(&app, WINDOW);
            }
        }
    });
}

fn build<R: Runtime>(app: &AppHandle<R>) {
    let saved = app
        .state::<Db>()
        .run(|s| s.setting(PLACE_KEY))
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str::<Dock>(&json).ok());
    let areas = areas(app);
    let Some(dock) = saved.or_else(|| areas.first().map(|a| Dock::start(*a))) else {
        return;
    };
    let Some(frame) = dock.frame(PILL, &areas) else {
        return;
    };
    *lock(&app.state::<Overlay>().dock) = Some(dock);
    let title = "Porridge is recording";
    panel::open(app, WINDOW, "index.html#overlay", title, frame, CORNER);
}

/// Let go after a drag: slide to the nearer side, and stay there from now on.
pub fn dropped<R: Runtime>(app: &AppHandle<R>) {
    let areas = areas(app);
    let Some(now) = panel::frame(app, WINDOW) else {
        return;
    };
    let Some(dock) = Dock::nearest(now, &areas) else {
        return;
    };
    *lock(&app.state::<Overlay>().dock) = Some(dock);
    if let Some(frame) = dock.frame((now.w, now.h), &areas) {
        panel::set_frame(app, WINDOW, frame, true);
    }
    if let Ok(json) = serde_json::to_string(&dock) {
        let _ = app.state::<Db>().run(|s| s.set_setting(PLACE_KEY, &json));
    }
}

/// Follows the main window's focus.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    if let ("main", tauri::WindowEvent::Focused(focused)) = (window.label(), event) {
        let app = window.app_handle();
        app.state::<Overlay>()
            .main_in_front
            .store(*focused, Ordering::Relaxed);
        sync(app);
    }
}

/// Opens the pill into the transcript, or closes it again.
#[tauri::command]
pub async fn overlay_expand<R: Runtime>(app: AppHandle<R>, expanded: bool) {
    let dock = *lock(&app.state::<Overlay>().dock);
    let size = if expanded { OPEN } else { PILL };
    if let Some(frame) = dock.and_then(|d| d.frame(size, &areas(&app))) {
        panel::set_frame(&app, WINDOW, frame, false);
    }
}

/// "Open note": the note being recorded, in the main window.
#[tauri::command]
pub async fn open_recording_note<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let Some(id) = app.state::<Recorder>().meeting_id().await else {
        return Err("Nothing is recording".into());
    };
    crate::tray::show_main(&app);
    app.emit("open-note", id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: 0.0,
        y: 25.0,
        w: 1440.0,
        h: 875.0,
    };
    /// To the left of the main one, as macOS lays them out.
    const SECOND: Area = Area {
        x: -1920.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };

    #[test]
    fn only_while_recording_behind_other_apps() {
        assert!(wanted(true, true, false));
        assert!(!wanted(true, true, true), "Porridge is in front");
        assert!(!wanted(true, false, false), "nothing is recording");
        assert!(!wanted(false, true, false), "turned off");
    }

    const BOTH: &[Area] = &[SCREEN, SECOND];

    fn at(x: f64, y: f64, (w, h): Size) -> Frame {
        Frame { x, y, w, h }
    }

    #[test]
    fn starts_on_the_right_and_opens_inwards() {
        let dock = Dock::start(SCREEN);
        let pill = dock.frame(PILL, BOTH).unwrap();
        let open = dock.frame(OPEN, BOTH).unwrap();
        assert_eq!(pill.x + pill.w, 1434.0);
        assert_eq!(open.x + open.w, 1434.0, "still on the side");
        assert_eq!(open.y, pill.y);
    }

    #[test]
    fn sticks_to_the_nearer_side_wherever_it_is_let_go() {
        let left = Dock::nearest(at(500.0, 300.0, PILL), BOTH).unwrap();
        assert_eq!(left.side, Side::Left);
        assert_eq!(left.frame(PILL, BOTH), Some(at(6.0, 300.0, PILL)));
        assert_eq!(left.frame(OPEN, BOTH), Some(at(6.0, 300.0, OPEN)));
        let right = Dock::nearest(at(900.0, 300.0, PILL), BOTH).unwrap();
        assert_eq!(right.frame(PILL, BOTH), Some(at(1316.0, 300.0, PILL)));
        // Off the top or bottom comes back on.
        let low = Dock::nearest(at(1300.0, 890.0, PILL), BOTH).unwrap();
        assert_eq!(low.frame(PILL, BOTH), Some(at(1316.0, 854.0, PILL)));
    }

    #[test]
    fn opening_near_the_bottom_stays_on_screen_and_closing_goes_back() {
        let dock = Dock::nearest(at(1300.0, 850.0, PILL), BOTH).unwrap();
        assert_eq!(dock.frame(OPEN, BOTH).unwrap().y, 574.0);
        assert_eq!(dock.frame(PILL, BOTH).unwrap().y, 850.0);
    }

    #[test]
    fn stays_on_the_screen_it_was_put_on_unless_that_is_gone() {
        let dock = Dock::nearest(at(-1800.0, 500.0, PILL), BOTH).unwrap();
        assert_eq!(dock.frame(PILL, BOTH).unwrap().x, -1914.0);
        assert_eq!(dock.frame(PILL, &[SCREEN]).unwrap().x, 6.0, "unplugged");
        assert_eq!(dock.frame(PILL, &[]), None);
        // Both screens meet at x = 0; each side belongs to its own screen.
        let seam = Dock::nearest(at(-130.0, 500.0, PILL), BOTH).unwrap();
        assert_eq!(seam.frame(PILL, BOTH).unwrap().x, -124.0);
    }

    #[test]
    fn the_saved_place_reads_back() {
        let dock = Dock::start(SCREEN);
        let json = serde_json::to_string(&dock).unwrap();
        assert_eq!(serde_json::from_str::<Dock>(&json).unwrap(), dock);
    }
}
