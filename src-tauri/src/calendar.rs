//! Google Calendar: what's coming up, and which event a note is about.
//!
//! Connecting is a separate consent from signing in, for read-only access, and
//! may be a different Google account. The refresh token stays in this Mac's
//! Keychain; the server adds the OAuth client secret when it's traded for a
//! short-lived access token, and keeps neither. Events come straight from
//! Google to this Mac.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use porridge_core::MeetingId;
use porridge_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::commands::{self, Db, Result};
use crate::google_sign_in as google;
use crate::secrets::CalendarSecret;

const SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";
const API: &str = "https://www.googleapis.com/calendar/v3/calendars/primary";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
/// The connected account and its events, in the settings table.
const KEY: &str = "calendar";
const SYNC_EVERY: TimeDelta = TimeDelta::minutes(5);
const POLL: Duration = Duration::from_secs(20);
/// A note started this close to an event's start is about that event.
const NEARBY: TimeDelta = TimeDelta::minutes(15);
/// Names notes get before anyone has named them.
const UNNAMED: [&str; 5] = ["", "New note", "Call", "Zoom call", "Google Meet call"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attendee {
    pub name: Option<String>,
    pub email: String,
}

/// Something in the calendar at a set time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    /// The recurring event this is an occurrence of.
    pub series: Option<String>,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Where to join the call.
    pub link: Option<String>,
    /// Everyone else who's invited (not rooms).
    pub attendees: Vec<Attendee>,
}

impl Event {
    /// Not just time set aside: there are other people or a call.
    fn is_meeting(&self) -> bool {
        !self.attendees.is_empty() || self.link.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    account: String,
    events: Vec<Event>,
}

fn saved(store: &Store) -> Option<Saved> {
    let json = store.setting(KEY).ok()??;
    serde_json::from_str(&json).ok()
}

/// The connected calendar's meetings.
pub fn events(store: &Store) -> Vec<Event> {
    saved(store).unwrap_or_default().events
}

fn save(app: &AppHandle<impl Runtime>, value: Option<&Saved>) -> Result<()> {
    let json = serde_json::to_string(&value).map_err(|e| e.to_string())?;
    app.state::<Db>().run(|s| s.set_setting(KEY, &json))
}

#[derive(Default)]
pub struct Calendar {
    /// Google's access token and when to stop using it.
    access: Mutex<Option<(String, DateTime<Utc>)>>,
    synced: Mutex<Option<DateTime<Utc>>>,
    /// Why the last sync failed.
    error: Mutex<Option<String>>,
    /// One sync, connect or disconnect at a time.
    busy: tokio::sync::Mutex<()>,
}

fn put<T>(slot: &Mutex<T>, value: T) {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

fn read<T: Clone>(slot: &Mutex<T>) -> T {
    slot.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Why a sync failed.
#[derive(Debug, PartialEq)]
enum Failed {
    /// Access was taken away or ran out: connect again.
    Disconnected,
    /// The access token was refused: get another one.
    Stale,
    Other(String),
}

impl From<String> for Failed {
    fn from(message: String) -> Self {
        Failed::Other(message)
    }
}

// ---------- reading events ----------

/// Google's event, or `None` if it's all-day, cancelled, declined, or only
/// says where I'm working.
fn parse(e: &Value) -> Option<Event> {
    let when = |side: &str| {
        DateTime::parse_from_rfc3339(e[side]["dateTime"].as_str()?)
            .ok()
            .map(|t| t.with_timezone(&Utc))
    };
    let invited = e["attendees"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let is = |a: &Value, flag: &str| a[flag].as_bool() == Some(true);
    if e["status"] == "cancelled"
        || e["eventType"] == "workingLocation"
        || invited
            .iter()
            .any(|a| is(a, "self") && a["responseStatus"] == "declined")
    {
        return None;
    }
    let attendees: Vec<Attendee> = invited
        .iter()
        .filter(|a| !is(a, "self") && !is(a, "resource"))
        .filter_map(|a| {
            Some(Attendee {
                name: a["displayName"].as_str().map(str::to_string),
                email: a["email"].as_str()?.to_string(),
            })
        })
        .collect();
    let title = e["summary"].as_str().unwrap_or_default().trim();
    Some(Event {
        id: e["id"].as_str()?.to_string(),
        series: e["recurringEventId"].as_str().map(str::to_string),
        title: if title.is_empty() {
            "Untitled event"
        } else {
            title
        }
        .to_string(),
        start: when("start")?,
        end: when("end")?,
        link: call_link(e),
        attendees,
    })
}

/// The call's link: the event's own video conference, or one pasted into the
/// location or description.
fn call_link(e: &Value) -> Option<String> {
    let entry = e["conferenceData"]["entryPoints"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["entryPointType"] == "video")
        .and_then(|p| p["uri"].as_str());
    let own = entry
        .or(e["hangoutLink"].as_str())
        .filter(|u| u.starts_with("https://"));
    if let Some(own) = own {
        return Some(own.to_string());
    }
    ["location", "description"]
        .iter()
        .filter_map(|f| e[*f].as_str())
        .flat_map(|text| text.split(|c: char| c.is_whitespace() || "\"'<>()".contains(c)))
        .find(|word| is_call(word))
        // Descriptions are HTML.
        .map(|word| word.replace("&amp;", "&"))
}

/// Anyone can put a link in an invitation, so only known call services count.
fn is_call(link: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(link) else {
        return false;
    };
    let on = |domain: &str| {
        url.host_str()
            .is_some_and(|h| h == domain || h.ends_with(&format!(".{domain}")))
    };
    url.scheme() == "https"
        && url.path().len() > 1
        && [
            "zoom.us",
            "meet.google.com",
            "teams.microsoft.com",
            "teams.live.com",
            "webex.com",
        ]
        .into_iter()
        .any(on)
}

/// The primary calendar from a month ago to two weeks ahead.
async fn fetch(
    http: &reqwest::Client,
    api: &str,
    access: &str,
    now: DateTime<Utc>,
) -> std::result::Result<Saved, Failed> {
    let calendar = get(http.get(api), access).await?;
    let mut events = Vec::new();
    let mut page = String::new();
    loop {
        let mut query = vec![
            ("singleEvents", "true".to_string()),
            ("orderBy", "startTime".into()),
            ("maxResults", "250".into()),
            ("timeMin", (now - TimeDelta::days(30)).to_rfc3339()),
            ("timeMax", (now + TimeDelta::days(14)).to_rfc3339()),
        ];
        if !page.is_empty() {
            query.push(("pageToken", page));
        }
        let url = reqwest::Url::parse_with_params(&format!("{api}/events"), &query)
            .map_err(|e| e.to_string())?;
        let body = get(http.get(url), access).await?;
        let items = body["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        events.extend(items.iter().filter_map(parse));
        page = body["nextPageToken"].as_str().unwrap_or_default().into();
        if page.is_empty() {
            break;
        }
    }
    Ok(Saved {
        // The primary calendar is named after its account.
        account: calendar["id"].as_str().unwrap_or("Google").to_string(),
        events,
    })
}

async fn get(request: reqwest::RequestBuilder, access: &str) -> std::result::Result<Value, Failed> {
    let unreachable = |_| Failed::Other("Google Calendar is unreachable".into());
    let resp = request
        .bearer_auth(access)
        .send()
        .await
        .map_err(unreachable)?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_default();
    if status.is_success() {
        return Ok(body);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(Failed::Stale);
    }
    let off = body["error"]["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|e| e["reason"] == "accessNotConfigured");
    Err(Failed::Other(if off {
        "Turn on the Google Calendar API in your server's Google Cloud project".into()
    } else {
        format!("Google Calendar answered {}", status.as_u16())
    }))
}

// ---------- tokens ----------

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: i64,
    refresh_token: Option<String>,
}

impl Tokens {
    fn access(&self) -> (String, DateTime<Utc>) {
        let life = TimeDelta::seconds(self.expires_in - 60);
        (self.access_token.clone(), Utc::now() + life)
    }
}

/// Asks the Porridge server for Google tokens.
async fn tokens(
    http: &reqwest::Client,
    (server, credential): &(String, String),
    route: &str,
    body: &impl Serialize,
) -> std::result::Result<Tokens, Failed> {
    let resp = http
        .post(format!("{server}/v1/calendar/google/{route}"))
        .bearer_auth(credential)
        .json(body)
        .send()
        .await
        .map_err(|_| format!("The server at {server} is unreachable"))?;
    match resp.status().as_u16() {
        200 => resp
            .json()
            .await
            .map_err(|_| Failed::Other("Unexpected answer from the server".into())),
        401 => Err("Sign in to your Porridge server again".to_string().into()),
        404 => Err(
            "The server is too old for calendars. Update porridge-server."
                .to_string()
                .into(),
        ),
        409 => Err(Failed::Disconnected),
        _ => Err(google::server_error(resp).await.into()),
    }
}

// ---------- syncing ----------

/// Keeps the events fresh, also after the Mac wakes up.
pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        loop {
            let last = read(&app.state::<Calendar>().synced);
            if last.is_none_or(|t| (Utc::now() - t).abs() >= SYNC_EVERY) {
                sync(&app).await;
            }
            tokio::time::sleep(POLL).await;
        }
    });
}

fn is_connected<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.state::<Db>()
        .run(|s| Ok(saved(s).is_some()))
        .unwrap_or(false)
}

async fn sync<R: Runtime>(app: &AppHandle<R>) {
    let calendar = app.state::<Calendar>();
    let _busy = calendar.busy.lock().await;
    // Checked first, so the Keychain isn't read for nothing.
    if !is_connected(app) {
        return;
    }
    put(&calendar.synced, Some(Utc::now()));
    let mut result = refresh(app).await;
    if result == Err(Failed::Stale) {
        put(&calendar.access, None);
        result = refresh(app).await;
    }
    let error = match result {
        Ok(()) => None,
        Err(Failed::Stale) => Some("Google Calendar refused access".to_string()),
        Err(Failed::Disconnected) => {
            let _ = forget(app);
            Some("Google Calendar was disconnected. Connect it again.".to_string())
        }
        Err(Failed::Other(message)) => Some(message),
    };
    put(&calendar.error, error);
    changed(app);
}

async fn refresh<R: Runtime>(app: &AppHandle<R>) -> std::result::Result<(), Failed> {
    let calendar = app.state::<Calendar>();
    let http = google::http()?;
    let access = match read(&calendar.access).filter(|(_, until)| *until > Utc::now()) {
        Some((access, _)) => access,
        None => {
            let refresh_token = app
                .state::<CalendarSecret>()
                .0
                .get()?
                .ok_or(Failed::Disconnected)?;
            let body = json!({ "refresh_token": refresh_token });
            let t = tokens(&http, &commands::server(app)?, "token", &body).await?;
            put(&calendar.access, Some(t.access()));
            t.access_token
        }
    };
    let latest = fetch(&http, API, &access, Utc::now()).await?;
    Ok(save(app, Some(&latest))?)
}

fn forget<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let calendar = app.state::<Calendar>();
    put(&calendar.access, None);
    put(&calendar.error, None);
    save(app, None)?;
    app.state::<CalendarSecret>().0.delete()
}

fn changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit("calendar", ());
}

// ---------- notes ----------

/// The meeting a note started at `now` is about: the nearest start, if close.
fn nearby(events: &[Event], now: DateTime<Utc>) -> Option<&Event> {
    events
        .iter()
        .filter(|e| e.is_meeting())
        .map(|e| ((e.start - now).abs(), e))
        .filter(|(away, _)| *away <= NEARBY)
        .min_by_key(|(away, _)| *away)
        .map(|(_, e)| e)
}

/// Mail services, whose domains say nothing about where someone works.
const PERSONAL: [&str; 8] = [
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "proton.me",
];

fn link(store: &Store, id: MeetingId, event: &Event) -> porridge_store::Result<()> {
    store.link_event(id, &event.id, event.series.as_deref())?;
    for a in &event.attendees {
        let company = a
            .email
            .rsplit_once('@')
            .map(|(_, domain)| domain.to_ascii_lowercase())
            .filter(|d| !PERSONAL.contains(&d.as_str()));
        let name = a.name.as_deref().unwrap_or(&a.email);
        let person = store.upsert_person(name, Some(&a.email), company.as_deref())?;
        store.add_attendee(id, person.id)?;
    }
    Ok(())
}

/// Ties a note that just started to the event happening now, and names it
/// after the event unless it already has a name. Returns whether it did.
fn link_nearby(store: &Store, id: MeetingId, now: DateTime<Utc>) -> porridge_store::Result<bool> {
    let Some(note) = store.get_meeting(id)?.map(|r| r.meeting) else {
        return Ok(false);
    };
    if note.calendar_event_id.is_some() {
        return Ok(false);
    }
    let events = events(store);
    let Some(event) = nearby(&events, now) else {
        return Ok(false);
    };
    // That meeting already has its note: this one is about something else.
    if store.note_for_event(&event.id)?.is_some() {
        return Ok(false);
    }
    link(store, id, event)?;
    if UNNAMED.contains(&note.title.trim()) {
        store.rename_meeting(id, &event.title)?;
    }
    Ok(true)
}

/// Called when a note starts recording.
pub fn link_started<R: Runtime>(app: &AppHandle<R>, id: MeetingId) {
    match app.state::<Db>().run(|s| link_nearby(s, id, Utc::now())) {
        Ok(true) => {
            let _ = app.emit("note-linked", id);
        }
        Ok(false) => {}
        Err(e) => eprintln!("porridge: couldn't match the note to the calendar: {e}"),
    }
}

/// The event's note, made if there isn't one yet.
pub fn note_for(store: &Store, event: &Event) -> porridge_store::Result<MeetingId> {
    if let Some(id) = store.note_for_event(&event.id)? {
        return Ok(id);
    }
    let id = store.create_meeting(&event.title)?.id;
    link(store, id, event)?;
    Ok(id)
}

// ---------- commands ----------

#[derive(Serialize)]
pub struct CalendarView {
    /// The connected account's email.
    account: Option<String>,
    error: Option<String>,
    /// Events that haven't ended, soonest first.
    upcoming: Vec<Event>,
}

#[tauri::command]
pub fn calendar_view(db: State<'_, Db>, calendar: State<'_, Calendar>) -> Result<CalendarView> {
    let saved = db.run(|s| Ok(saved(s)))?;
    let now = Utc::now();
    Ok(CalendarView {
        account: saved.as_ref().map(|s| s.account.clone()),
        error: read(&calendar.error),
        upcoming: saved
            .unwrap_or_default()
            .events
            .into_iter()
            .filter(|e| e.end > now)
            .collect(),
    })
}

/// Asks for read-only calendar access in the browser, then reads the events.
#[tauri::command]
pub async fn connect_calendar<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let server = commands::server(&app)?;
    let http = google::http()?;
    let ask = [
        ("scope", SCOPE),
        // A refresh token, even if this account was connected before.
        ("access_type", "offline"),
        ("prompt", "consent select_account"),
    ];
    let grant = google::authorize(&http, &server.0, &ask, |url| {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|e| format!("Couldn't open the browser: {e}"))
    })
    .await?;
    let explain = |failed| match failed {
        Failed::Other(message) => message,
        _ => "Google refused access to the calendar. Try again.".to_string(),
    };
    let got = tokens(&http, &server, "connect", &grant)
        .await
        .map_err(explain)?;
    let refresh_token = got
        .refresh_token
        .as_deref()
        .ok_or("Unexpected answer from the server")?;
    let latest = fetch(&http, API, &got.access_token, Utc::now())
        .await
        .map_err(explain)?;

    let calendar = app.state::<Calendar>();
    let _busy = calendar.busy.lock().await;
    app.state::<CalendarSecret>().0.set(refresh_token)?;
    save(&app, Some(&latest))?;
    put(&calendar.access, Some(got.access()));
    put(&calendar.synced, Some(Utc::now()));
    put(&calendar.error, None);
    changed(&app);
    Ok(())
}

/// Forgets the calendar and its events here, and hands Google its token back.
#[tauri::command]
pub async fn disconnect_calendar<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    let calendar = app.state::<Calendar>();
    let _busy = calendar.busy.lock().await;
    if !is_connected(&app) {
        return Ok(());
    }
    let token = app.state::<CalendarSecret>().0.get().ok().flatten();
    forget(&app)?;
    changed(&app);
    if let Some(token) = token {
        // Best effort: it's already forgotten here.
        let form = [("token", token)];
        let _ = google::http()?.post(REVOKE_URL).form(&form).send().await;
    }
    Ok(())
}

/// The note for a meeting in the calendar (made on first use).
#[tauri::command]
pub fn open_event(db: State<'_, Db>, id: String) -> Result<MeetingId> {
    db.run(|s| {
        let event = saved(s).and_then(|c| c.events.into_iter().find(|e| e.id == id));
        event.map(|e| note_for(s, &e)).transpose()
    })?
    .ok_or_else(|| "That meeting is no longer in your calendar".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Query;
    use axum::http::{HeaderMap, StatusCode};
    use axum::{Json, Router, routing::get as route, routing::post};
    use std::collections::HashMap;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn raw() -> Value {
        json!({
            "id": "abc_20261221T150000Z",
            "recurringEventId": "abc",
            "status": "confirmed",
            "summary": "Weekly sync",
            "start": { "dateTime": "2026-12-21T10:00:00-05:00" },
            "end": { "dateTime": "2026-12-21T10:30:00-05:00" },
            "hangoutLink": "https://meet.google.com/abc-defg-hij",
            "attendees": [
                { "email": "me@example.com", "self": true, "responseStatus": "accepted" },
                { "email": "dana@acme.test", "displayName": "Dana" },
                { "email": "lee@gmail.com" },
                { "email": "room-1@resource.calendar.google.com", "resource": true }
            ]
        })
    }

    fn with(key: &str, value: Value) -> Value {
        let mut e = raw();
        e[key] = value;
        e
    }

    #[test]
    fn reads_a_meeting() {
        let e = parse(&raw()).unwrap();
        assert_eq!(
            (e.title.as_str(), e.series.as_deref()),
            ("Weekly sync", Some("abc"))
        );
        assert_eq!(e.start, at("2026-12-21T15:00:00Z"));
        assert_eq!(
            e.link.as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        let emails: Vec<_> = e.attendees.iter().map(|a| a.email.as_str()).collect();
        assert_eq!(
            emails,
            ["dana@acme.test", "lee@gmail.com"],
            "not me or the room"
        );
    }

    #[test]
    fn skips_what_is_not_coming_up() {
        assert_eq!(parse(&with("status", json!("cancelled"))), None);
        assert_eq!(
            parse(&with("start", json!({ "date": "2026-12-21" }))),
            None,
            "all day"
        );
        let declined =
            json!([{ "email": "me@example.com", "self": true, "responseStatus": "declined" }]);
        assert_eq!(parse(&with("attendees", declined)), None);
        let mut focus = with("attendees", json!([]));
        focus["hangoutLink"] = Value::Null;
        let focus = parse(&focus).expect("time for myself is still shown");
        assert!(!focus.is_meeting());
        let now = focus.start;
        assert_eq!(
            nearby(&[focus], now),
            None,
            "but isn't what a call is about"
        );
        assert_eq!(parse(&with("eventType", json!("workingLocation"))), None);
    }

    #[test]
    fn finds_call_links_but_only_from_known_services() {
        let link = |field: &str, text: &str| {
            let mut e = with(field, json!(text));
            e["hangoutLink"] = Value::Null;
            call_link(&e)
        };
        assert_eq!(
            link("location", "Zoom: https://acme.zoom.us/j/123?pwd=x").as_deref(),
            Some("https://acme.zoom.us/j/123?pwd=x")
        );
        assert_eq!(
            link(
                "description",
                r#"<a href="https://zoom.us/j/9?a=1&amp;b=2">Join</a>"#
            )
            .as_deref(),
            Some("https://zoom.us/j/9?a=1&b=2")
        );
        for no in [
            "https://example.com/zoom.us/j/1",
            "https://notzoom.us/j/1",
            "http://zoom.us/j/1",
            "https://zoom.us@example.com/j/1",
            "Room 4",
        ] {
            assert_eq!(link("location", no), None, "{no}");
        }
    }

    fn store_with(events: Vec<Event>) -> Store {
        let store = Store::open_in_memory().unwrap();
        let account = "me@example.com".into();
        let json = serde_json::to_string(&Saved { account, events }).unwrap();
        store.set_setting(KEY, &json).unwrap();
        store
    }

    #[test]
    fn a_note_started_near_an_event_takes_its_name_and_people() {
        let store = store_with(vec![parse(&raw()).unwrap()]);
        let title = |id| store.get_meeting(id).unwrap().unwrap().meeting.title;

        let early = store.create_meeting("New note").unwrap().id;
        link_nearby(&store, early, at("2026-12-21T14:44:00Z")).unwrap();
        assert_eq!(title(early), "New note", "16 minutes before is too early");

        let note = store.create_meeting("Zoom call").unwrap().id;
        assert!(link_nearby(&store, note, at("2026-12-21T15:15:00Z")).unwrap());
        assert_eq!(title(note), "Weekly sync");
        let people = store.attendees(note).unwrap();
        let known: Vec<_> = people
            .iter()
            .map(|p| (p.name.as_str(), p.company_domain.as_deref()))
            .collect();
        assert_eq!(
            known,
            [("Dana", Some("acme.test")), ("lee@gmail.com", None)]
        );

        // The event has its note now.
        let second = store.create_meeting("New note").unwrap().id;
        link_nearby(&store, second, at("2026-12-21T15:05:00Z")).unwrap();
        assert_eq!(title(second), "New note");
    }

    #[test]
    fn a_name_i_gave_the_note_is_kept() {
        let store = store_with(vec![parse(&raw()).unwrap()]);
        let note = store.create_meeting("Pricing chat").unwrap().id;
        assert!(link_nearby(&store, note, at("2026-12-21T15:00:00Z")).unwrap());
        let m = store.get_meeting(note).unwrap().unwrap().meeting;
        assert_eq!(m.title, "Pricing chat");
        assert!(m.calendar_event_id.is_some(), "still linked");
    }

    #[test]
    fn an_event_has_one_note() {
        let event = parse(&raw()).unwrap();
        let store = store_with(vec![event.clone()]);
        let id = note_for(&store, &event).unwrap();
        assert_eq!(note_for(&store, &event).unwrap(), id);
        assert_eq!(store.attendees(id).unwrap().len(), 2);
    }

    #[test]
    fn nothing_connected_links_nothing() {
        let store = Store::open_in_memory().unwrap();
        // What disconnecting leaves behind.
        store.set_setting(KEY, "null").unwrap();
        assert_eq!(saved(&store), None);
        let note = store.create_meeting("New note").unwrap().id;
        assert!(!link_nearby(&store, note, Utc::now()).unwrap());
    }

    async fn serve(router: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn fetches_every_page() {
        let events = |headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
            if headers["authorization"] != "Bearer good" {
                return Err(StatusCode::UNAUTHORIZED);
            }
            assert_eq!(q["singleEvents"], "true");
            assert!(
                q["timeMin"].starts_with("2026-11-21") && q["timeMax"].starts_with("2027-01-04")
            );
            Ok(Json(match q.get("pageToken") {
                None => json!({ "items": [raw()], "nextPageToken": "p2" }),
                Some(_) => json!({ "items": [with("id", json!("second"))] }),
            }))
        };
        let url = serve(
            Router::new()
                .route(
                    "/cal",
                    route(|| async { Json(json!({ "id": "me@example.com" })) }),
                )
                .route("/cal/events", route(events)),
        )
        .await;
        let http = google::http().unwrap();
        let now = at("2026-12-21T15:00:00Z");
        let got = fetch(&http, &format!("{url}/cal"), "good", now)
            .await
            .unwrap();
        assert_eq!(got.account, "me@example.com");
        assert_eq!(got.events.len(), 2);
        let refused = fetch(&http, &format!("{url}/cal"), "old", now).await;
        assert_eq!(refused, Err(Failed::Stale));
    }

    #[tokio::test]
    async fn says_when_the_calendar_api_is_off() {
        let off = || async {
            let body = json!({ "error": { "errors": [{ "reason": "accessNotConfigured" }] } });
            (StatusCode::FORBIDDEN, Json(body))
        };
        let url = serve(Router::new().route("/cal", route(off))).await;
        let got = fetch(
            &google::http().unwrap(),
            &format!("{url}/cal"),
            "good",
            Utc::now(),
        )
        .await;
        assert!(matches!(got, Err(Failed::Other(m)) if m.contains("Turn on")));
    }

    #[tokio::test]
    async fn asks_the_server_for_tokens() {
        let answer = |Json(body): Json<Value>| async move {
            match body["refresh_token"].as_str() {
                Some("good") => Ok(Json(
                    json!({ "access_token": "ya29.a", "expires_in": 3599 }),
                )),
                _ => Err(StatusCode::CONFLICT),
            }
        };
        let url = serve(Router::new().route("/v1/calendar/google/token", post(answer))).await;
        let http = google::http().unwrap();
        let server = (url, "pss_x".to_string());
        let ask = |token: &str| json!({ "refresh_token": token });
        let got = tokens(&http, &server, "token", &ask("good"))
            .await
            .ok()
            .unwrap();
        assert_eq!(got.access_token, "ya29.a");
        let gone = tokens(&http, &server, "token", &ask("revoked")).await;
        assert_eq!(gone.err(), Some(Failed::Disconnected));
        let old = tokens(&http, &server, "elsewhere", &ask("good")).await;
        assert!(matches!(old.err(), Some(Failed::Other(m)) if m.contains("too old")));
    }
}
