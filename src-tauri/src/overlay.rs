//! The overlay: everything Notabo shows above other apps. It's a small pill
//! while a note is recording and Notabo isn't in front, and it turns into a
//! card for a call that was noticed, a meeting about to start, or a recording
//! about to stop. It sticks to the left or right side of the screen: dragging
//! it picks the side and the height, and it slides to the edge when let go.
//!
//! The page draws and animates all of that (src/components/Overlay.tsx) inside
//! one see-through panel that never changes size. The pill is in the middle of
//! it, so there's room to grow whichever side it's on.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::commands::{Db, Recorder};
use crate::detect::{EndingView, Prompt};
use crate::panel::{self, Frame};
use crate::reminder::ReminderView;
use crate::settings::Settings;

pub const WINDOW: &str = "overlay";
/// The same sizes as in src/components/Overlay.tsx.
const PILL: Size = (32.0, 56.0);
const STAGE: Size = (720.0, 520.0);
/// How long the page takes to slide everything out.
const LEAVING: Duration = Duration::from_millis(320);
/// How often to check whether the mouse is over it.
const LOOK: Duration = Duration::from_millis(40);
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
    /// Where the page can be clicked, in its own coordinates.
    solid: Mutex<Vec<Frame>>,
    /// Counts panels, so that each is watched only while it's the one there.
    panels: AtomicU64,
}

/// What the page shows.
#[derive(Clone, Serialize)]
pub struct View {
    side: Side,
    /// From the pill's top down to the lowest it may go.
    room: f64,
    /// Show the pill.
    recording: bool,
    detected: Option<Prompt>,
    reminder: Option<ReminderView>,
    ending: Option<EndingView>,
}

impl View {
    fn is_empty(&self) -> bool {
        !self.recording
            && self.detected.is_none()
            && self.reminder.is_none()
            && self.ending.is_none()
    }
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

    /// The pill's place on screen, moved up if it would run off the bottom.
    fn pill(self, areas: &[Area]) -> Option<Frame> {
        let (w, h) = PILL;
        let a = area_for(self.screen, areas)?;
        let x = match self.side {
            Side::Left => a.x + GAP,
            Side::Right => a.x + a.w - GAP - w,
        };
        let y = self.y.min(a.y + a.h - GAP - h).max(a.y + GAP);
        Some(Frame { x, y, w, h })
    }

    /// From the pill's top down to the lowest anything may go.
    fn room(self, areas: &[Area]) -> f64 {
        match (self.pill(areas), area_for(self.screen, areas)) {
            (Some(p), Some(a)) => a.y + a.h - GAP - p.y,
            _ => PILL.1,
        }
    }
}

/// The panel that has the pill at `pill`, in its middle.
fn stage(pill: Frame) -> Frame {
    Frame {
        x: pill.x - (STAGE.0 - pill.w) / 2.0,
        y: pill.y - (STAGE.1 - pill.h) / 2.0,
        w: STAGE.0,
        h: STAGE.1,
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

/// A recording started from a popup, so the user is in the call: Notabo gets
/// out of the way, leaving the overlay. The app is hidden rather than its
/// window minimized, so the keyboard goes back to the call.
pub fn step_aside<R: Runtime>(app: &AppHandle<R>) {
    app.state::<Overlay>()
        .main_in_front
        .store(false, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    let _ = app.hide();
    #[cfg(not(target_os = "macos"))]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.minimize();
    }
    sync(app);
}

fn view<R: Runtime>(app: &AppHandle<R>) -> View {
    let state = app.state::<Overlay>();
    let dock = *lock(&state.dock);
    let recording = app.state::<Recorder>().active.load(Ordering::Relaxed);
    View {
        side: dock.map_or(Side::Right, |d| d.side),
        room: dock.map_or(STAGE.1 / 2.0, |d| d.room(&areas(app))),
        recording: wanted(
            turned_on(app),
            recording,
            state.main_in_front.load(Ordering::Relaxed),
        ),
        detected: crate::detect::prompt(app),
        reminder: crate::reminder::view(app),
        ending: crate::detect::ending(app),
    }
}

/// Shows or hides the overlay to match what's going on. Safe to call often
/// and from anywhere: the work happens on its own thread.
pub fn sync<R: Runtime>(app: &AppHandle<R>) {
    // Still starting up: nothing is going on yet.
    if app.try_state::<Recorder>().is_none() || app.try_state::<Db>().is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Overlay>();
        let _one = lock(&state.syncing);
        let now = view(&app);
        let built = app.get_webview_window(WINDOW).is_some();
        if !now.is_empty() {
            if built {
                panel::show(&app, WINDOW);
                let _ = app.emit_to(WINDOW, "overlay", now);
            } else {
                // It asks for the view itself once it has loaded.
                build(&app);
            }
        } else if built {
            let _ = app.emit_to(WINDOW, "overlay", now);
            std::thread::sleep(LEAVING);
            if !view(&app).is_empty() {
                // Another call to this is waiting to show it.
                return;
            }
            // Kept while recording, so it comes back at once with its lines.
            if app.state::<Recorder>().active.load(Ordering::Relaxed) {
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
    let Some(pill) = dock.pill(&areas) else {
        return;
    };
    let state = app.state::<Overlay>();
    *lock(&state.dock) = Some(dock);
    lock(&state.solid).clear();
    panel::open(app, WINDOW, "index.html#overlay", "Notabo", stage(pill));
    watch_mouse(app, state.panels.fetch_add(1, Ordering::Relaxed) + 1);
}

/// Lets clicks beside the shape through to the app behind, and tells the page
/// when the mouse comes and goes: it can't see the mouse once it's outside.
fn watch_mouse<R: Runtime>(app: &AppHandle<R>, panel: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut was = false;
        loop {
            tokio::time::sleep(LOOK).await;
            let state = app.state::<Overlay>();
            if state.panels.load(Ordering::Relaxed) != panel
                || app.get_webview_window(WINDOW).is_none()
            {
                return;
            }
            let solid = lock(&state.solid).clone();
            if let Some(over) = panel::catch_clicks(&app, WINDOW, solid)
                && over != was
            {
                was = over;
                let _ = app.emit_to(WINDOW, "overlay-mouse", over);
            }
        }
    });
}

/// Let go after a drag: slide to the nearer side, and stay there from now on.
pub fn dropped<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<Overlay>();
    let (Some(now), Some(shape)) = (
        panel::frame(app, WINDOW),
        lock(&state.solid).first().copied(),
    ) else {
        return;
    };
    let areas = areas(app);
    let shape = Frame {
        x: now.x + shape.x,
        y: now.y + shape.y,
        ..shape
    };
    let Some(dock) = Dock::nearest(shape, &areas) else {
        return;
    };
    *lock(&state.dock) = Some(dock);
    let _ = app.emit_to(WINDOW, "overlay", view(app));
    if let Some(pill) = dock.pill(&areas) {
        panel::set_frame(app, WINDOW, stage(pill), true);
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

#[tauri::command]
pub async fn overlay_view<R: Runtime>(app: AppHandle<R>) -> View {
    view(&app)
}

/// Where the page's shape is, so that only clicks on it are taken. The first
/// is the shape itself, the rest what's open beside it.
#[tauri::command]
pub fn overlay_solid(overlay: State<'_, Overlay>, areas: Vec<Frame>) {
    *lock(&overlay.solid) = areas;
}

/// A click on the pill: the note being recorded, in the main window.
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
        assert!(!wanted(true, true, true), "Notabo is in front");
        assert!(!wanted(true, false, false), "nothing is recording");
        assert!(!wanted(false, true, false), "turned off");
    }

    const BOTH: &[Area] = &[SCREEN, SECOND];

    fn at(x: f64, y: f64, (w, h): Size) -> Frame {
        Frame { x, y, w, h }
    }

    #[test]
    fn starts_on_the_right_with_the_pill_in_the_middle_of_the_panel() {
        let pill = Dock::start(SCREEN).pill(BOTH).unwrap();
        assert_eq!(pill.x + pill.w, 1434.0);
        let stage = stage(pill);
        assert_eq!(stage.x + stage.w / 2.0, pill.x + pill.w / 2.0);
        assert_eq!(stage.y + stage.h / 2.0, pill.y + pill.h / 2.0);
    }

    #[test]
    fn sticks_to_the_nearer_side_wherever_it_is_let_go() {
        let left = Dock::nearest(at(500.0, 300.0, PILL), BOTH).unwrap();
        assert_eq!(left.side, Side::Left);
        assert_eq!(left.pill(BOTH), Some(at(6.0, 300.0, PILL)));
        let right = Dock::nearest(at(900.0, 300.0, PILL), BOTH).unwrap();
        assert_eq!(right.pill(BOTH), Some(at(1402.0, 300.0, PILL)));
        // Off the top or bottom comes back on.
        let low = Dock::nearest(at(1300.0, 890.0, PILL), BOTH).unwrap();
        assert_eq!(low.pill(BOTH), Some(at(1402.0, 838.0, PILL)));
    }

    #[test]
    fn says_how_far_down_there_is_room_to_open() {
        let room = |y| Dock::nearest(at(1300.0, y, PILL), BOTH).unwrap().room(BOTH);
        assert_eq!(room(300.0), 594.0);
        assert_eq!(room(890.0), PILL.1, "at the bottom, just the pill");
    }

    #[test]
    fn stays_on_the_screen_it_was_put_on_unless_that_is_gone() {
        let dock = Dock::nearest(at(-1800.0, 500.0, PILL), BOTH).unwrap();
        assert_eq!(dock.pill(BOTH).unwrap().x, -1914.0);
        assert_eq!(dock.pill(&[SCREEN]).unwrap().x, 6.0, "unplugged");
        assert_eq!(dock.pill(&[]), None);
        // Both screens meet at x = 0; each side belongs to its own screen.
        let seam = Dock::nearest(at(-130.0, 500.0, PILL), BOTH).unwrap();
        assert_eq!(seam.pill(BOTH).unwrap().x, -38.0);
    }

    #[test]
    fn the_saved_place_reads_back() {
        let dock = Dock::start(SCREEN);
        let json = serde_json::to_string(&dock).unwrap();
        assert_eq!(serde_json::from_str::<Dock>(&json).unwrap(), dock);
    }
}
