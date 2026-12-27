//! A minute before a meeting in the calendar with other people in it, the
//! overlay offers to join the call and start its note in one click.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use notabo_core::MeetingId;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use notabo_core::event::Event;

use crate::app_icon::CallApp;
use crate::calendar;
use crate::commands::{self, Db, Recorder, Result};
use crate::overlay;
use crate::settings::Settings;

const BEFORE: TimeDelta = TimeDelta::minutes(1);
/// How long into the meeting it stays (or still shows, if the Mac was asleep).
const AFTER: TimeDelta = TimeDelta::minutes(5);
/// "Remind me again".
const SNOOZE: TimeDelta = TimeDelta::minutes(2);
/// After joining without notes, how long not to offer them for that call.
const JOINING: Duration = Duration::from_secs(3 * 60);
const POLL: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Inner {
    showing: Option<Event>,
    /// Meetings already reminded about. One that moves counts again.
    done: HashSet<(String, DateTime<Utc>)>,
    /// One to be reminded about again, and when.
    snoozed: Option<(Event, DateTime<Utc>)>,
    joined_without_notes: Option<Instant>,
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
        if let Some((event, _)) = self.snoozed.take_if(|(_, at)| now >= *at) {
            // Unless it was moved, cancelled or joined meanwhile.
            return events
                .iter()
                .find(|e| e.id == event.id && e.start == event.start)
                .cloned();
        }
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

    fn snooze(&mut self, now: DateTime<Utc>) {
        self.snoozed = self.showing.take().map(|e| (e, now + SNOOZE));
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
        overlay::sync(app);
    }
}

pub fn hide<R: Runtime>(app: &AppHandle<R>) {
    app.state::<Reminder>().lock().showing = None;
    overlay::sync(app);
}

pub fn joined_without_notes<R: Runtime>(app: &AppHandle<R>) -> bool {
    let state = app.state::<Reminder>();
    let at = state.lock().joined_without_notes;
    at.is_some_and(|t| t.elapsed() < JOINING)
}

#[derive(Clone, Serialize)]
pub struct ReminderView {
    title: String,
    start: DateTime<Utc>,
    /// There's a call to join.
    can_join: bool,
    /// Whose logo to show.
    app: Option<CallApp>,
    /// When the reminder goes away by itself.
    until: DateTime<Utc>,
}

pub fn view<R: Runtime>(app: &AppHandle<R>) -> Option<ReminderView> {
    app.state::<Reminder>()
        .lock()
        .showing
        .as_ref()
        .map(|e| ReminderView {
            title: e.title.clone(),
            start: e.start,
            can_join: e.link.is_some(),
            app: e.link.as_deref().and_then(CallApp::of_link),
            until: (e.start + AFTER).min(e.end),
        })
}

#[tauri::command]
pub fn dismiss_reminder<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}

#[tauri::command]
pub fn snooze_reminder<R: Runtime>(app: AppHandle<R>) {
    app.state::<Reminder>().lock().snooze(Utc::now());
    overlay::sync(&app);
}

/// "Join and take notes": opens the call and starts the meeting's note.
/// "Join without notes" only opens it.
#[tauri::command]
pub async fn join_reminder<R: Runtime>(app: AppHandle<R>, take_notes: bool) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let event = app.state::<Reminder>().lock().showing.clone();
    let event = event.ok_or("That meeting isn't coming up any more")?;
    let started = if take_notes {
        start(&app, &event).await
    } else {
        app.state::<Reminder>().lock().joined_without_notes = Some(Instant::now());
        Ok(())
    };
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
    use notabo_core::event::Attendee;

    fn at(s: &str) -> DateTime<Utc> {
        format!("2026-12-21T{s}Z").parse().unwrap()
    }

    fn event(id: &str, start: &str, people: usize) -> Event {
        let someone = Attendee {
            name: None,
            email: "dana@example.com".into(),
            reply: None,
        };
        Event {
            id: id.into(),
            series: None,
            title: id.into(),
            start: at(start),
            end: at(start) + TimeDelta::minutes(30),
            link: Some("https://meet.google.com/abc-defg-hij".into()),
            attendees: vec![someone; people],
            organizer: None,
            platform: None,
            place: None,
            agenda: None,
            attachments: vec![],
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
    fn a_snoozed_one_comes_back_once() {
        let events = [event("a", "15:00:00", 1)];
        let mut r = Inner::default();
        r.showing = r.next(&events, at("14:59:00"));
        r.snooze(at("14:59:10"));
        assert_eq!(r.showing, None);
        assert_eq!(r.next(&events, at("15:01:00")), None);
        assert_eq!(r.next(&events, at("15:01:10")).unwrap().id, "a");
        assert_eq!(r.next(&events, at("15:01:13")), None);

        r.showing = Some(events[0].clone());
        r.snooze(at("15:01:20"));
        assert_eq!(r.next(&[], at("15:03:20")), None, "its note was started");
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
