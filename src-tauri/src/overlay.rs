//! The overlay: a small pill above other apps while a note is recording and
//! Porridge isn't in front. It opens up to show the live transcript.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::{Db, Recorder};
use crate::panel::{self, Frame};
use crate::settings::Settings;

pub const WINDOW: &str = "overlay";
const PILL: Size = (118.0, 40.0);
const OPEN: Size = (340.0, 320.0);
const CORNER: f64 = 20.0;
/// Kept clear of the screen's edges.
const MARGIN: f64 = 12.0;
/// Where the pill was last put, in the settings table.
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
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Default)]
pub struct Overlay {
    main_in_front: AtomicBool,
    place: Mutex<Place>,
    /// One show or hide at a time.
    syncing: Mutex<()>,
}

#[derive(Default, Clone, Copy)]
struct Place {
    /// The pill's top-right corner. Opening grows to the left and down.
    corner: Option<Point>,
    /// Where we last moved the window to, to tell our moves from the user's.
    put: Option<Point>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the overlay should be on screen.
fn wanted(turned_on: bool, recording: bool, main_in_front: bool) -> bool {
    turned_on && recording && !main_in_front
}

/// The right edge of the screen, halfway down: clear of the call's controls.
fn default_corner(a: Area) -> Point {
    (a.x + a.w - MARGIN, a.y + (a.h - PILL.1) / 2.0)
}

/// The window's top-left for a pill whose top-right is at `corner`, moved as
/// little as needed to be fully on screen.
fn top_left(corner: Point, size: Size, a: Area) -> Point {
    let clamp = |v: f64, lo: f64, hi: f64| v.min(hi).max(lo);
    (
        clamp(corner.0 - size.0, a.x, a.x + a.w - size.0),
        clamp(corner.1, a.y, a.y + a.h - size.1),
    )
}

/// The screen `corner` is on, or else the first (it was unplugged).
fn area_for(corner: Point, areas: &[Area]) -> Option<Area> {
    areas
        .iter()
        .find(|a| a.contains(corner))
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
        let on = app
            .state::<Db>()
            .run(|s| Ok(Settings::load(s).unwrap_or_default()))
            .unwrap_or_default()
            .transcription
            .show_overlay;
        let built = app.get_webview_window(WINDOW).is_some();
        if wanted(on, recording, state.main_in_front.load(Ordering::Relaxed)) {
            if built {
                panel::show(&app, WINDOW);
            } else {
                build(&app);
            }
        } else if built {
            settle(&app);
            remember(&app);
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
        .and_then(|json| serde_json::from_str::<Point>(&json).ok());
    let areas = areas(app);
    let Some(&primary) = areas.first() else {
        return;
    };
    let corner = saved.unwrap_or_else(|| default_corner(primary));
    let at = top_left(corner, PILL, area_for(corner, &areas).unwrap_or(primary));
    *lock(&app.state::<Overlay>().place) = Place {
        corner: Some(corner),
        put: Some(at),
    };
    let title = "Porridge is recording";
    panel::open(
        app,
        WINDOW,
        "index.html#overlay",
        title,
        frame(at, PILL),
        CORNER,
    );
}

fn frame((x, y): Point, (w, h): Size) -> Frame {
    Frame { x, y, w, h }
}

/// Takes note of where the user dragged it, if they did.
fn settle<R: Runtime>(app: &AppHandle<R>) {
    if let Some(now) = panel::frame(app, WINDOW) {
        lock(&app.state::<Overlay>().place).settle(now);
    }
}

/// Keeps where the user put the pill for next time.
fn remember<R: Runtime>(app: &AppHandle<R>) {
    let corner = lock(&app.state::<Overlay>().place).corner;
    if let Some(json) = corner.and_then(|c| serde_json::to_string(&c).ok()) {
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

impl Place {
    /// The window is at `now`. If that's not where we put it, the user
    /// dragged it, and that's where the pill goes back to from now on.
    fn settle(&mut self, now: Frame) {
        let ours = self
            .put
            .is_some_and(|p| (p.0 - now.x).abs() < 1.5 && (p.1 - now.y).abs() < 1.5);
        if !ours {
            self.corner = Some((now.x + now.w, now.y));
            self.put = Some((now.x, now.y));
        }
    }
}

/// Opens the pill into the transcript, or closes it again.
#[tauri::command]
pub async fn overlay_expand<R: Runtime>(app: AppHandle<R>, expanded: bool) {
    if app.get_webview_window(WINDOW).is_none() {
        return;
    }
    settle(&app);
    let areas = areas(&app);
    let size = if expanded { OPEN } else { PILL };
    let at = {
        let state = app.state::<Overlay>();
        let mut place = lock(&state.place);
        let Some(corner) = place.corner else { return };
        let Some(area) = area_for(corner, &areas) else {
            return;
        };
        let at = top_left(corner, size, area);
        place.put = Some(at);
        at
    };
    panel::set_frame(&app, WINDOW, frame(at, size));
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

    #[test]
    fn starts_on_the_right_and_opens_to_the_left() {
        let corner = default_corner(SCREEN);
        let pill = top_left(corner, PILL, SCREEN);
        let open = top_left(corner, OPEN, SCREEN);
        assert_eq!(pill.0 + PILL.0, 1428.0);
        assert_eq!(open.0 + OPEN.0, 1428.0, "the right edge stays put");
        assert_eq!(open.1, pill.1);
    }

    #[test]
    fn opening_near_the_bottom_stays_on_screen_and_closing_goes_back() {
        let corner = (300.0, 850.0);
        assert_eq!(top_left(corner, OPEN, SCREEN), (0.0, 580.0));
        assert_eq!(top_left(corner, PILL, SCREEN), (182.0, 850.0));
    }

    #[test]
    fn stays_on_the_screen_it_was_put_on_unless_that_is_gone() {
        let corner = (-100.0, 500.0);
        assert_eq!(area_for(corner, &[SCREEN, SECOND]), Some(SECOND));
        assert_eq!(area_for(corner, &[SCREEN]), Some(SCREEN));
        let at = top_left(corner, PILL, SCREEN);
        assert_eq!(at, (0.0, 500.0), "back on a screen that exists");
        assert_eq!(area_for(corner, &[]), None);
    }

    #[test]
    fn only_the_users_moves_change_where_it_goes_back_to() {
        let mut p = Place {
            corner: Some((300.0, 850.0)),
            put: Some((0.0, 580.0)),
        };
        p.settle(frame((0.4, 580.0), OPEN));
        assert_eq!(p.corner, Some((300.0, 850.0)), "where we put it");
        p.settle(frame((100.0, 200.0), OPEN));
        assert_eq!(p.corner, Some((440.0, 200.0)), "dragged while open");
        p.settle(frame((100.0, 200.0), OPEN));
        assert_eq!(p.corner, Some((440.0, 200.0)));
    }
}
