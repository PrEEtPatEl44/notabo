//! A minute before a meeting in the calendar with other people in it, a small
//! window offers to join the call and start its note in one click.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use porridge_core::MeetingId;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::calendar::{self, Event};
use crate::commands::{self, Db, Recorder, Result};
use crate::settings::Settings;
use crate::{detect, panel};

pub const WINDOW: &str = "reminder";
const BEFORE: TimeDelta = TimeDelta::minutes(1);
/// How long into the meeting it stays (or still shows, if the Mac was asleep).
const AFTER: TimeDelta = TimeDelta::minutes(5);
const POLL: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Inner {
    showing: Option<Event>,
    /// Meetings already reminded about. One that moves counts again.
    done: HashSet<(String, DateTime<Utc>)>,
}

#[derive(Default)]
pub struct Reminder(Mutex<Inner>);

impl Reminder {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn is_near(event: &Event, now: DateTime<Utc>) -> bool {
    now >= event.start - BEFORE && now < (event.start + AFTER).min(event.end)
}

impl Inner {
    /// The meeting to remind about now, once. Of two at the same time, the
    /// one with a call to join.
    fn next(&mut self, events: &[Event], now: DateTime<Utc>) -> Option<Event> {
        let event = events
            .iter()
            .filter(|e| is_near(e, now) && !e.attendees.is_empty())
            .filter(|e| !self.done.contains(&(e.id.clone(), e.start)))
            .max_by_key(|e| (e.start, e.link.is_some()))?
            .clone();
        // Any others starting around now would only cover this one up.
        for e in events.iter().filter(|e| is_near(e, now)) {
            self.done.insert((e.id.clone(), e.start));
        }
        Some(event)
    }
}

pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(POLL).await;
            tick(&app).await;
        }
    });
}

async fn tick<R: Runtime>(app: &AppHandle<R>) {
    let recording = app.state::<Recorder>().meeting_id().await;
    let loaded = app.state::<Db>().run(|s| {
        let about = match recording {
            Some(id) => s.get_meeting(id)?.and_then(|r| r.meeting.calendar_event_id),
            None => None,
        };
        let on = Settings::load(s).unwrap_or_default().detection.remind;
        Ok((on, about, calendar::events(s)))
    });
    let Ok((on, about, mut events)) = loaded else {
        return;
    };
    // Its note is already being taken.
    events.retain(|e| Some(&e.id) != about.as_ref());
    let now = Utc::now();
    let state = app.state::<Reminder>();

    let over = state
        .lock()
        .showing
        .as_ref()
        .is_some_and(|e| !on || !is_near(e, now) || Some(&e.id) == about.as_ref());
    if over {
        hide(app);
    }
    let due = if on {
        state.lock().next(&events, now)
    } else {
        None
    };
    if let Some(event) = due {
        state.lock().showing = Some(event);
        if app.get_webview_window(WINDOW).is_some() {
            let _ = app.emit_to(WINDOW, "reminder", ());
            panel::show(app, WINDOW);
        } else {
            // Under "Meeting detected" and "Stopping soon", if they're there.
            let covered = [detect::WINDOW, detect::ENDING_WINDOW]
                .iter()
                .any(|w| app.get_webview_window(w).is_some());
            let slot = if covered { 2 } else { 0 };
            detect::popup(app, WINDOW, "reminder", "Meeting starting", slot, 400.0);
        }
    }
}

pub fn hide<R: Runtime>(app: &AppHandle<R>) {
    app.state::<Reminder>().lock().showing = None;
    panel::close(app, WINDOW);
}

#[derive(Serialize)]
pub struct ReminderView {
    title: String,
    start: DateTime<Utc>,
    /// There's a call to join.
    can_join: bool,
}

#[tauri::command]
pub fn reminder_meeting(reminder: State<'_, Reminder>) -> Option<ReminderView> {
    reminder.lock().showing.as_ref().map(|e| ReminderView {
        title: e.title.clone(),
        start: e.start,
        can_join: e.link.is_some(),
    })
}

#[tauri::command]
pub fn dismiss_reminder<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}

/// "Join and take notes": opens the call and starts the meeting's note.
#[tauri::command]
pub async fn join_reminder<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let event = app.state::<Reminder>().lock().showing.clone();
    let event = event.ok_or("That meeting isn't coming up any more")?;
    let started = start(&app, &event).await;
    // Being in the call matters more than the note: join either way.
    if let Some(link) = &event.link {
        app.opener()
            .open_url(link, None::<&str>)
            .map_err(|e| format!("Couldn't open the call: {e}"))?;
    }
    started?;
    hide(&app);
    Ok(())
}

async fn start<R: Runtime>(app: &AppHandle<R>, event: &Event) -> Result<()> {
    let id: MeetingId = app.state::<Db>().run(|s| calendar::note_for(s, event))?;
    match app.state::<Recorder>().meeting_id().await {
        Some(current) if current == id => return Ok(()),
        // Going into the next meeting ends the one before.
        Some(_) => commands::stop_and_enhance(app).await?,
        None => {}
    }
    commands::take_notes(app, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Attendee;

    fn at(s: &str) -> DateTime<Utc> {
        format!("2026-12-21T{s}Z").parse().unwrap()
    }

    fn event(id: &str, start: &str, people: usize) -> Event {
        let someone = Attendee {
            name: None,
            email: "dana@example.com".into(),
        };
        Event {
            id: id.into(),
            series: None,
            title: id.into(),
            start: at(start),
            end: at(start) + TimeDelta::minutes(30),
            link: Some("https://meet.google.com/abc-defg-hij".into()),
            attendees: vec![someone; people],
        }
    }

    #[test]
    fn reminds_once_a_minute_before() {
        let events = [event("a", "15:00:00", 1)];
        let mut r = Inner::default();
        assert_eq!(r.next(&events, at("14:58:59")), None);
        assert_eq!(r.next(&events, at("14:59:00")).unwrap().id, "a");
        assert_eq!(r.next(&events, at("14:59:03")), None, "only once");

        // Moved to later: that's a new time to be reminded of.
        let moved = [event("a", "15:30:00", 1)];
        assert!(r.next(&moved, at("15:29:10")).is_some());
    }

    #[test]
    fn only_meetings_with_someone_else() {
        let mut r = Inner::default();
        assert_eq!(
            r.next(&[event("solo", "15:00:00", 0)], at("14:59:30")),
            None
        );
    }

    #[test]
    fn late_after_sleep_but_not_too_late() {
        let events = [event("a", "15:00:00", 1)];
        assert!(Inner::default().next(&events, at("15:04:59")).is_some());
        assert_eq!(Inner::default().next(&events, at("15:05:00")), None);
    }

    #[test]
    fn two_at_once_show_the_one_with_a_call() {
        let mut room = event("room", "15:00:00", 2);
        room.link = None;
        for events in [
            [room.clone(), event("call", "15:00:00", 1)],
            [event("call", "15:00:00", 1), room.clone()],
        ] {
            let mut r = Inner::default();
            assert_eq!(r.next(&events, at("14:59:00")).unwrap().id, "call");
            assert_eq!(
                r.next(&events, at("14:59:03")),
                None,
                "not one after the other"
            );
        }
    }
}
