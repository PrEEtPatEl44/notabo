//! Chat across meetings, from Home. Nothing leaves the Mac until a question is
//! asked, and then only the notes and transcript parts that fit it.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone, Utc};
use notabo_core::{MeetingId, RecipeScope};
use notabo_llm::library::{Input, Meeting, Place, prompt, words};
use notabo_store::{LibraryChat, LibraryExchange};
use serde::Serialize;
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

use crate::commands::{Db, ai_client, expand_recipe, load_settings};

type Result<T> = std::result::Result<T, String>;

/// Meetings looked at when the question is about something, about a stretch of
/// time, or about nothing in particular.
const FITTING: usize = 8;
const IN_PERIOD: usize = 15;
const LATEST: usize = 6;

/// Sent to the UI as `library-chat` while an answer streams. `run` is the
/// UI's number for the question, so a dropped one can't mix with the next.
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    Started { run: u32, places: Vec<Place> },
    Delta { run: u32, text: String },
}

#[derive(Serialize, Debug)]
pub struct Answer {
    /// The saved chat it's in; null if that was deleted meanwhile.
    chat: Option<Uuid>,
    content: String,
    /// Where each `[T#]` in the answer points.
    cites: BTreeMap<u32, Place>,
    /// The meetings it was answered from, best first.
    meetings: Vec<Looked>,
}

#[derive(Serialize, Debug)]
struct Looked {
    id: MeetingId,
    title: String,
}

/// Answers a question from the meetings it's about. `history` is the
/// conversation so far (role, text) and `previous` the meetings its last answer
/// came from: a follow-up is about those too. The answer is saved in the chat
/// `chat_id`, or in a new one without it, even if the UI has moved on.
#[tauri::command]
pub async fn ask_library<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    run: u32,
    question: String,
    recipe_command: Option<String>,
    history: Vec<(String, String)>,
    previous: Vec<MeetingId>,
    chat_id: Option<Uuid>,
) -> Result<Answer> {
    let db = app.state::<Db>();
    let typed = question.trim().to_string();
    let weekly = recipe_command.as_deref() == Some("weekly-recap");
    let (question, label) = expand_recipe(
        &db,
        typed.clone(),
        recipe_command.as_deref(),
        RecipeScope::MultiMeeting,
    )?;
    let client = ai_client(&app)?;

    let now = Local::now();
    // A recipe says how to answer; only what's typed after it says about what.
    let about = words(&typed);
    let period = period(&typed, now.date_naive())
        .or_else(|| weekly.then(|| (now.date_naive() - Days::new(7), now.date_naive())));
    let ids = pick(&db, &about, period, &previous)?;
    let mut records = Vec::new();
    for id in ids {
        if let Some(record) = db.run(|s| s.get_meeting(id))? {
            let transcript = db.run(|s| s.transcript(id))?;
            let people: Vec<String> = db
                .run(|s| s.attendees(id))?
                .iter()
                .map(|p| p.display_name())
                .collect();
            let calendar = db.run(|s| s.event(id))?.0.map(|e| e.brief());
            records.push((record, transcript, people, calendar));
        }
    }
    if records.is_empty() {
        return Err("There are no notes to look through yet".into());
    }
    let meetings: Vec<Meeting> = records
        .iter()
        .map(|(r, transcript, people, calendar)| Meeting {
            id: r.meeting.id,
            title: match r.meeting.title.trim() {
                "" => "Untitled",
                title => title,
            },
            when: spoken(r.meeting.started_at.with_timezone(&Local)),
            people: people.clone(),
            calendar: calendar.as_deref(),
            raw_notes: &r.raw_notes,
            enhanced: r.enhanced_notes.as_deref(),
            transcript,
        })
        .collect();
    let (messages, places) = prompt(&Input {
        now: &spoken(now),
        meetings: &meetings,
        words: &about,
        history: &history,
        question: &question,
    });
    let _ = app.emit(
        "library-chat",
        Event::Started {
            run,
            places: places.clone(),
        },
    );
    let mut rx = client
        .stream_chat(&load_settings(&db).ai.chat_model, &messages)
        .await
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    while let Some(delta) = rx.recv().await {
        let delta = delta.map_err(|e| e.to_string())?;
        text.push_str(&delta);
        let _ = app.emit("library-chat", Event::Delta { run, text: delta });
    }
    let content = text.trim().to_string();
    if content.is_empty() {
        return Err("The AI model returned an empty answer; try again".into());
    }
    let cites: BTreeMap<u32, Place> =
        notabo_llm::chat::cited(&content, &vec![(0, 0); places.len()])
            .into_keys()
            .map(|n| (n, places[n as usize - 1].clone()))
            .collect();
    let meetings: Vec<Looked> = meetings
        .iter()
        .map(|m| Looked {
            id: m.id,
            title: m.title.into(),
        })
        .collect();
    let json = |v: serde_json::Result<serde_json::Value>| v.map_err(|e| e.to_string());
    let exchange = LibraryExchange {
        // A recipe's own prompt isn't something the user asked.
        question: typed,
        label,
        answer: content.clone(),
        cites: json(serde_json::to_value(&cites))?,
        meetings: json(serde_json::to_value(&meetings))?,
    };
    let chat = db.run(|s| s.append_library_exchange(chat_id, &exchange))?;
    Ok(Answer {
        chat,
        content,
        cites,
        meetings,
    })
}

/// Saved chats about all meetings, the last one used first.
#[tauri::command]
pub fn list_library_chats(db: State<'_, Db>) -> Result<Vec<LibraryChat>> {
    db.run(|s| s.library_chats())
}

#[tauri::command]
pub fn get_library_chat(db: State<'_, Db>, chat_id: Uuid) -> Result<Vec<LibraryExchange>> {
    db.run(|s| s.library_chat(chat_id))
}

#[tauri::command]
pub fn delete_library_chat(db: State<'_, Db>, chat_id: Uuid) -> Result<()> {
    db.run(|s| s.delete_library_chat(chat_id))
}

/// The meetings to answer from.
fn pick(
    db: &Db,
    about: &[String],
    period: Option<(NaiveDate, NaiveDate)>,
    previous: &[MeetingId],
) -> Result<Vec<MeetingId>> {
    if let Some((from, to)) = period {
        let ids = db.run(|s| {
            s.meetings_between(
                Some(midnight(from)),
                Some(midnight(to + Days::new(1))),
                IN_PERIOD,
            )
        })?;
        let fit = db.run(|s| s.mentioning(about, usize::MAX))?;
        let both: Vec<_> = ids.iter().copied().filter(|i| fit.contains(i)).collect();
        return Ok(if both.is_empty() { ids } else { both });
    }
    let mut ids = db.run(|s| s.mentioning(about, FITTING))?;
    // A follow-up ("and who said that?") is still about the same meetings.
    for id in previous {
        if ids.len() < FITTING && !ids.contains(id) {
            ids.push(*id);
        }
    }
    if ids.is_empty() {
        ids = db.run(|s| s.meetings_between(None, None, LATEST))?;
    }
    Ok(ids)
}

/// The days a question names, first and last.
fn period(question: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let q = question.to_lowercase();
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());
    let first = today.with_day(1)?;
    Some(match () {
        _ if q.contains("yesterday") => (today - Days::new(1), today - Days::new(1)),
        _ if q.contains("last week") => (monday - Days::new(7), monday - Days::new(1)),
        // On a Monday, "this week" would be empty: look back seven days at least.
        _ if q.contains("this week") || q.contains("weekly") => {
            (monday.min(today - Days::new(6)), today)
        }
        _ if q.contains("last month") => {
            let end = first - Days::new(1);
            (end.with_day(1)?, end)
        }
        _ if q.contains("this month") => (first, today),
        _ if q.contains("today") => (today, today),
        _ => return None,
    })
}

fn midnight(day: NaiveDate) -> DateTime<Utc> {
    let start = day.and_time(chrono::NaiveTime::MIN);
    // Clocks can skip midnight; then the day starts at UTC's, close enough.
    Local
        .from_local_datetime(&start)
        .earliest()
        .map_or_else(|| start.and_utc(), |d| d.with_timezone(&Utc))
}

fn spoken(at: DateTime<Local>) -> String {
    at.format("%A, %B %-d, %Y, %-I:%M %p").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notabo_store::Store;

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn reads_the_days_a_question_names() {
        let tuesday = day("2026-12-22");
        let p = |q: &str| period(q, tuesday).map(|(a, b)| (a.to_string(), b.to_string()));
        let days = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(
            p("What changed this week?"),
            days("2026-12-16", "2026-12-22")
        );
        assert_eq!(
            p("Who came up LAST WEEK?"),
            days("2026-12-14", "2026-12-20")
        );
        assert_eq!(p("and yesterday"), days("2026-12-21", "2026-12-21"));
        assert_eq!(p("last month's calls"), days("2026-11-01", "2026-11-30"));
        assert_eq!(p("What did Dana want?"), None);
    }

    #[test]
    fn picks_what_fits_then_the_last_answers_then_the_latest() {
        let store = Store::open_in_memory().unwrap();
        let ids: Vec<MeetingId> = (0..10)
            .map(|i| {
                let m = store.create_meeting(&format!("Meeting {i}")).unwrap();
                store.set_raw_notes(m.id, &format!("topic{i}")).unwrap();
                m.id
            })
            .collect();
        let db = Db::new(Ok(store));
        let find = |q: &str, period, previous: &[MeetingId]| {
            pick(&db, &words(q), period, previous).unwrap()
        };
        assert_eq!(find("What about topic3?", None, &[]), [ids[3]]);
        assert_eq!(find("And topic4?", None, &[ids[3]]), [ids[4], ids[3]]);
        assert_eq!(find("Who said that?", None, &[ids[3]]), [ids[3]]);
        assert_eq!(find("What do I owe people?", None, &[]).len(), LATEST);
        let today = Local::now().date_naive();
        assert_eq!(
            find("What did we say today?", Some((today, today)), &[]).len(),
            10
        );
        assert_eq!(find("topic5 today", Some((today, today)), &[]), [ids[5]]);
    }
}
