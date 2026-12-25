//! notabo-store against real database files.

use std::sync::{Arc, Barrier};

use chrono::{Duration, Utc};
use notabo_core::{
    Channel, Meeting, MeetingId, MeetingKind, MeetingPlatform, NoteBlock, Recipe, RecipeScope,
    SourceRef, Template, TranscriptSegment,
};
use notabo_store::{LibraryExchange, Store, StoreError};
use uuid::Uuid;

const LATEST: usize = 11;

fn segment(id: MeetingId, channel: Channel, at: u64, text: &str) -> TranscriptSegment {
    TranscriptSegment {
        meeting_id: id,
        channel,
        speaker: (channel == Channel::System).then(|| "speaker_1".to_string()),
        person_id: None,
        name: None,
        start_ms: at,
        end_ms: at + 1000,
        text: text.into(),
        is_final: true,
    }
}

fn meeting_at(title: &str, started_at: chrono::DateTime<Utc>) -> Meeting {
    Meeting {
        id: Uuid::now_v7(),
        title: title.into(),
        started_at,
        ended_at: None,
        platform: None,
        kind: None,
        calendar_event_id: None,
        template_id: None,
    }
}

#[test]
fn migrates_once_and_reopens_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notabo.db");
    let id = {
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), LATEST);
        store.create_meeting("Kept across restarts").unwrap().id
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST);
    let mode: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal", "readers (MCP) can run while the app writes");
    let rec = store.get_meeting(id).unwrap().unwrap();
    assert_eq!(rec.meeting.title, "Kept across restarts");
}

#[test]
fn refuses_a_database_from_a_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notabo.db");
    drop(Store::open(&path).unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::TooNew { found: 99, .. })
    ));
}

/// The app and the MCP server may open a brand-new file at the same moment.
#[test]
fn concurrent_first_opens_are_safe() {
    let dir = tempfile::tempdir().unwrap();
    let path = Arc::new(dir.path().join("notabo.db"));
    let barrier = Arc::new(Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                let store = Store::open(&*path).expect("open");
                store.create_meeting("from a thread").expect("write");
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let store = Store::open(&*path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST);
    assert_eq!(store.list_meetings(10, 0).unwrap().len(), 4);
}

#[test]
fn meeting_lifecycle_round_trips_every_field() {
    let store = Store::open_in_memory().unwrap();
    let started = Utc::now() - Duration::minutes(30);
    let m = Meeting {
        platform: Some(MeetingPlatform::GoogleMeet),
        kind: Some(MeetingKind::CustomerCall),
        calendar_event_id: Some("evt-1".into()),
        template_id: Some("sales".into()),
        ..meeting_at("Acme renewal", started)
    };
    store.insert_meeting(&m).unwrap();
    store.rename_meeting(m.id, "Acme renewal (Q3)").unwrap();
    store
        .set_raw_notes(m.id, "- pricing concern\n- follow up Friday")
        .unwrap();
    let blocks = vec![NoteBlock {
        text: "Acme thinks pricing is high".into(),
        ai_generated: true,
        sources: vec![SourceRef::Transcript {
            start_ms: 12_000,
            end_ms: 15_000,
        }],
    }];
    store.set_enhanced_notes(m.id, &blocks, false).unwrap();
    assert!(!store.get_meeting(m.id).unwrap().unwrap().enhanced_edited);
    store.set_enhanced_notes(m.id, &blocks, true).unwrap();
    assert!(store.get_meeting(m.id).unwrap().unwrap().enhanced_edited);
    let ended = Utc::now();
    store.end_meeting(m.id, ended).unwrap();

    let rec = store.get_meeting(m.id).unwrap().unwrap();
    assert_eq!(rec.meeting.title, "Acme renewal (Q3)");
    assert_eq!(rec.meeting.platform, Some(MeetingPlatform::GoogleMeet));
    assert_eq!(rec.meeting.kind, Some(MeetingKind::CustomerCall));
    assert_eq!(rec.meeting.calendar_event_id.as_deref(), Some("evt-1"));
    assert_eq!(rec.meeting.template_id.as_deref(), Some("sales"));
    assert_eq!(
        rec.meeting.started_at.timestamp_millis(),
        started.timestamp_millis()
    );
    assert_eq!(
        rec.meeting.ended_at.unwrap().timestamp_millis(),
        ended.timestamp_millis()
    );
    assert_eq!(rec.raw_notes, "- pricing concern\n- follow up Friday");
    let enhanced = rec.enhanced_notes.unwrap();
    assert_eq!(enhanced[0].text, "Acme thinks pricing is high");
    assert!(enhanced[0].ai_generated);
    assert!(rec.updated_at >= rec.created_at);
    assert!(rec.deleted_at.is_none());
}

#[test]
fn the_calls_echo_is_not_in_the_transcript() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Standup").unwrap();
    let say = |channel, at, text: &str| {
        let s = segment(m.id, channel, at, text);
        store.append_segment(&s).unwrap();
        s
    };
    say(Channel::System, 0, "The water pump is broken again.");
    say(Channel::Mic, 200, "the water pump is broken again");
    say(
        Channel::System,
        60_000,
        "Could you get two quotes by Friday?",
    );
    let mixed = say(
        Channel::Mic,
        60_200,
        "could you get two quotes by friday sure I will",
    );
    let texts = || -> Vec<String> {
        let lines = store.transcript(m.id).unwrap();
        lines.into_iter().map(|s| s.text).collect()
    };
    let clean = [
        "The water pump is broken again.",
        "Could you get two quotes by Friday?",
        "Sure I will",
    ];
    assert_eq!(texts(), clean);

    // Taken out of what's stored, search finds only what's left.
    let mine = say(Channel::Mic, 90_000, "greenhouse roof");
    assert_eq!(store.search("greenhouse", 10).unwrap().len(), 1);
    store.trim_segment(&mine, "roof").unwrap();
    assert!(store.search("greenhouse", 10).unwrap().is_empty());
    store.trim_segment(&mine, "").unwrap(); // not there any more: nothing happens
    let mine = segment(m.id, Channel::Mic, 90_000, "roof");
    store.trim_segment(&mine, "").unwrap();
    assert!(store.search("roof", 10).unwrap().is_empty());
    store.trim_segment(&mixed, "Sure I will").unwrap();
    assert_eq!(texts(), clean);
}

#[test]
fn transcript_keeps_order_channels_and_speakers() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Standup").unwrap();
    store
        .append_segment(&segment(m.id, Channel::System, 2_000, "Them second"))
        .unwrap();
    store
        .append_segment(&segment(m.id, Channel::Mic, 0, "Me first"))
        .unwrap();
    let mut interim = segment(m.id, Channel::Mic, 3_000, "partial");
    interim.is_final = false;
    assert!(matches!(
        store.append_segment(&interim),
        Err(StoreError::Invalid(_))
    ));

    let t = store.transcript(m.id).unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].channel, Channel::Mic);
    assert_eq!(t[0].text, "Me first");
    assert_eq!(t[0].speaker, None);
    assert_eq!(t[1].channel, Channel::System);
    assert_eq!(t[1].speaker.as_deref(), Some("speaker_1"));
    assert_eq!((t[1].start_ms, t[1].end_ms), (2_000, 3_000));
}

#[test]
fn segment_for_unknown_meeting_is_rejected() {
    let store = Store::open_in_memory().unwrap();
    let orphan = segment(Uuid::now_v7(), Channel::Mic, 0, "orphan");
    assert!(store.append_segment(&orphan).is_err());
}

#[test]
fn search_finds_titles_notes_and_transcript_and_follows_edits() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Acme renewal").unwrap();
    store.set_raw_notes(m.id, "discount for the pilot").unwrap();
    store
        .append_segment(&segment(m.id, Channel::System, 0, "Pricing looks too high"))
        .unwrap();

    let fields = |q: &str| -> Vec<String> {
        store
            .search(q, 10)
            .unwrap()
            .into_iter()
            .map(|h| h.field)
            .collect()
    };
    assert_eq!(fields("acme"), vec!["title"]);
    assert_eq!(fields("discount"), vec!["notes"]);
    assert_eq!(fields("pricing"), vec!["transcript"]);
    assert_eq!(fields("pric"), vec!["transcript"], "last word is a prefix");
    assert_eq!(fields("high pricing"), vec!["transcript"], "any order");
    let hit = &store.search("pricing", 1).unwrap()[0];
    assert!(hit.snippet.contains("[Pricing]"), "{}", hit.snippet);
    assert_eq!(hit.meeting_id, m.id);

    // Edits replace the old text in the index.
    store
        .set_raw_notes(m.id, "no discount after all, annual plan")
        .unwrap();
    store.rename_meeting(m.id, "Globex intro").unwrap();
    assert!(fields("pilot").is_empty());
    assert!(fields("acme").is_empty());
    assert_eq!(fields("globex"), vec!["title"]);
    assert_eq!(fields("annual"), vec!["notes"]);
}

#[test]
fn search_tolerates_any_typed_text() {
    let store = Store::open_in_memory().unwrap();
    store.create_meeting("Q3 \"board\" review: OR NOT").unwrap();
    for q in [
        "\"", "board\"", "review:", "OR", "NOT", "-", "(", "q3 board", "   ", "*",
    ] {
        store
            .search(q, 5)
            .unwrap_or_else(|e| panic!("query {q:?} failed: {e}"));
    }
    assert_eq!(store.search("board\"", 5).unwrap().len(), 1);
}

#[test]
fn trash_hides_restore_returns_purge_removes() {
    let store = Store::open_in_memory().unwrap();
    let keep = store.create_meeting("Keep me").unwrap();
    let gone = store.create_meeting("Pricing sync").unwrap();
    store
        .append_segment(&segment(gone.id, Channel::Mic, 0, "pricing pricing"))
        .unwrap();

    store.trash(gone.id).unwrap();
    let listed: Vec<_> = store
        .list_meetings(10, 0)
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(listed, vec![keep.id]);
    assert!(
        store.search("pricing", 10).unwrap().is_empty(),
        "trashed meetings aren't searchable"
    );
    assert_eq!(store.list_trash().unwrap()[0].id, gone.id);
    assert!(
        store
            .get_meeting(gone.id)
            .unwrap()
            .unwrap()
            .deleted_at
            .is_some()
    );

    store.restore(gone.id).unwrap();
    assert_eq!(store.search("pricing", 10).unwrap().len(), 2);
    assert!(store.list_trash().unwrap().is_empty());

    store.trash(gone.id).unwrap();
    assert_eq!(store.empty_trash().unwrap(), 1);
    assert!(store.get_meeting(gone.id).unwrap().is_none());
    assert!(
        store.transcript(gone.id).unwrap().is_empty(),
        "transcript deleted with the meeting"
    );
    assert!(matches!(
        store.restore(gone.id),
        Err(StoreError::NotFound(_))
    ));
    assert!(store.get_meeting(keep.id).unwrap().is_some());
}

#[test]
fn list_is_newest_first_with_paging() {
    let store = Store::open_in_memory().unwrap();
    let now = Utc::now();
    for i in 0..5 {
        store
            .insert_meeting(&meeting_at(&format!("m{i}"), now - Duration::hours(5 - i)))
            .unwrap();
    }
    let titles = |limit, offset| -> Vec<String> {
        store
            .list_meetings(limit, offset)
            .unwrap()
            .into_iter()
            .map(|m| m.title)
            .collect()
    };
    assert_eq!(titles(3, 0), vec!["m4", "m3", "m2"]);
    assert_eq!(titles(3, 3), vec!["m1", "m0"]);
}

#[test]
fn edits_to_missing_meetings_report_not_found() {
    let store = Store::open_in_memory().unwrap();
    let id = Uuid::now_v7();
    assert!(matches!(
        store.rename_meeting(id, "x"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.set_raw_notes(id, "x"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(store.trash(id), Err(StoreError::NotFound(_))));
    assert!(matches!(store.purge(id), Err(StoreError::NotFound(_))));
}

#[test]
fn people_dedupe_by_email_and_attach_to_meetings() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Intro").unwrap();
    let a = store
        .upsert_person("Dana", Some("Dana@Acme.com"), Some("acme.com"))
        .unwrap();
    let again = store
        .upsert_person("Dana Scully", Some("dana@acme.com "), None)
        .unwrap();
    assert_eq!(a.id, again.id, "same email is the same person");
    assert_eq!(again.name, "Dana Scully");
    assert_eq!(
        again.company_domain.as_deref(),
        Some("acme.com"),
        "kept when not given"
    );
    let b = store.upsert_person("Alex", None, None).unwrap();
    store.add_attendee(m.id, a.id).unwrap();
    store.add_attendee(m.id, b.id).unwrap();
    store.add_attendee(m.id, b.id).unwrap();
    let names: Vec<_> = store
        .attendees(m.id)
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, vec!["Alex", "Dana Scully"]);
}

#[test]
fn templates_and_recipes_round_trip() {
    let store = Store::open_in_memory().unwrap();
    let t = Template {
        id: "sales".into(),
        name: "Sales call".into(),
        instructions: "Pain, budget, next steps".into(),
        built_in: true,
    };
    store.upsert_template(&t).unwrap();
    store
        .upsert_template(&Template {
            name: "Sales discovery".into(),
            ..t.clone()
        })
        .unwrap();
    let templates = store.templates().unwrap();
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].name, "Sales discovery");

    let r = Recipe {
        id: "followup".into(),
        slash_command: "/follow-up".into(),
        name: "Follow-up email".into(),
        prompt: "Write a follow-up email".into(),
        scope: RecipeScope::SingleMeeting,
        built_in: true,
    };
    store.upsert_recipe(&r).unwrap();
    let recipes = store.recipes().unwrap();
    assert_eq!(recipes[0].scope, RecipeScope::SingleMeeting);
    assert_eq!(recipes[0].slash_command, "/follow-up");
}

/// A database written by the first release (schema v1) upgrades in place and
/// keeps its meetings, transcript and search index.
#[test]
fn upgrades_a_v1_database_without_losing_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notabo.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute(
            "INSERT INTO meetings (id, title, started_at, created_at, updated_at)
             VALUES (?1, 'Old meeting', '2026-12-01T10:00:00.000Z',
                     '2026-12-01T10:00:00.000Z', '2026-12-01T10:00:00.000Z')",
            [Uuid::nil().to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO search_index (meeting_id, field, body) VALUES (?1, 'title', 'Old meeting')",
            [Uuid::nil().to_string()],
        )
        .unwrap();
    }

    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST);
    let rec = store.get_meeting(Uuid::nil()).unwrap().unwrap();
    assert_eq!(rec.meeting.title, "Old meeting");
    assert_eq!(store.search("old", 5).unwrap().len(), 1);

    // The new settings table works on the upgraded file.
    assert_eq!(store.setting("app").unwrap(), None);
    store.set_setting("app", "{\"a\":1}").unwrap();
    store.set_setting("app", "{\"a\":2}").unwrap();
    assert_eq!(store.setting("app").unwrap().as_deref(), Some("{\"a\":2}"));
}

#[test]
fn templates_attach_to_meetings_and_deleting_falls_back() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("1:1").unwrap();
    let t = notabo_core::Template {
        id: "custom-1".into(),
        name: "Mine".into(),
        instructions: "Bullets only".into(),
        built_in: false,
    };
    store.upsert_template(&t).unwrap();
    store.set_meeting_template(m.id, Some("custom-1")).unwrap();
    let r = store.get_meeting(m.id).unwrap().unwrap();
    assert_eq!(r.meeting.template_id.as_deref(), Some("custom-1"));
    store.delete_template("custom-1").unwrap();
    assert!(store.templates().unwrap().is_empty());
    let r = store.get_meeting(m.id).unwrap().unwrap();
    assert_eq!(r.meeting.template_id, None);
}

#[test]
fn chat_is_kept_per_meeting_in_order() {
    let store = Store::open_in_memory().unwrap();
    let a = store.create_meeting("a").unwrap();
    let b = store.create_meeting("b").unwrap();
    let cites = notabo_store::Cites::from([(2, (5_000, 7_000))]);
    store
        .append_chat_exchange(a.id, "What did I miss?", None, "Pricing [T2]", &cites)
        .unwrap();
    store
        .append_chat_exchange(
            b.id,
            "List every action item",
            Some("/action-items"),
            "x",
            &Default::default(),
        )
        .unwrap();
    assert_eq!(
        store.chat(b.id).unwrap()[0].label.as_deref(),
        Some("/action-items")
    );
    let chat = store.chat(a.id).unwrap();
    assert_eq!(
        chat.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(),
        ["user", "assistant"]
    );
    assert_eq!(chat[1].content, "Pricing [T2]");
    assert_eq!(chat[1].cites, cites, "citations stay pinned to their times");
    store.purge(a.id).unwrap();
    assert!(store.chat(a.id).unwrap().is_empty());
}

#[test]
fn custom_recipes_round_trip_and_delete() {
    let store = Store::open_in_memory().unwrap();
    let r = notabo_core::Recipe {
        id: "r1".into(),
        slash_command: "standup-summary".into(),
        name: "Standup summary".into(),
        prompt: "Summarise".into(),
        scope: notabo_core::RecipeScope::SingleMeeting,
        built_in: false,
    };
    store.upsert_recipe(&r).unwrap();
    assert_eq!(store.recipes().unwrap()[0].slash_command, "standup-summary");
    store.delete_recipe("r1").unwrap();
    assert!(store.recipes().unwrap().is_empty());
}

#[test]
fn read_only_open_sees_writes_and_refuses_to_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("p.db");
    let writer = Store::open(&path).unwrap();
    let m = writer.create_meeting("Weekly sync").unwrap();
    let p = writer
        .upsert_person("Ada", Some("ada@example.com"), None)
        .unwrap();
    writer.add_attendee(m.id, p.id).unwrap();

    let reader = Store::open_read_only(&path).unwrap();
    assert_eq!(reader.list_meetings(10, 0).unwrap().len(), 1);
    let people = reader.people().unwrap();
    assert_eq!((people[0].0.name.as_str(), people[0].1), ("Ada", 1));
    // Later writes by the app are visible to the open reader.
    writer.create_meeting("Retro").unwrap();
    assert_eq!(reader.list_meetings(10, 0).unwrap().len(), 2);
    assert!(reader.create_meeting("nope").is_err(), "read-only");
}

#[test]
fn read_only_open_needs_an_up_to_date_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version = 1;")
        .unwrap();
    assert!(matches!(
        Store::open_read_only(&path),
        Err(notabo_store::StoreError::Outdated { .. })
    ));
    assert!(Store::open_read_only(dir.path().join("missing.db")).is_err());
}

fn event(id: &str, series: &str) -> notabo_core::event::Event {
    serde_json::from_value(serde_json::json!({
        "id": id, "series": series, "title": "Weekly sync", "link": null, "attendees": [],
        "start": "2026-12-21T15:00:00Z", "end": "2026-12-21T15:30:00Z",
    }))
    .unwrap()
}

#[test]
fn only_the_user_replaces_a_name_the_user_gave() {
    use notabo_store::TitleFrom::{Ai, Calendar};
    let store = Store::open_in_memory().unwrap();
    let id = store.create_meeting("Zoom call").unwrap().id;
    let title = || store.get_meeting(id).unwrap().unwrap().meeting.title;
    assert_eq!(store.unnamed().unwrap(), [id]);
    assert!(store.name_meeting(id, "Pump repairs", Ai).unwrap());
    assert!(!store.is_unnamed(id).unwrap());
    assert!(!store.name_meeting(id, "Another", Ai).unwrap());
    assert!(store.name_meeting(id, "Weekly sync", Calendar).unwrap());
    assert!(!store.name_meeting(id, "Another", Ai).unwrap());
    assert_eq!(store.search("weekly", 5).unwrap().len(), 1);
    assert!(store.search("pump", 5).unwrap().is_empty());

    store.forget_calendar_title(id, "New note").unwrap();
    assert_eq!(
        (title(), store.is_unnamed(id).unwrap()),
        ("New note".into(), true)
    );
    // The user can even choose the name it had.
    store.rename_meeting(id, "New note").unwrap();
    assert!(!store.name_meeting(id, "Pump repairs", Ai).unwrap());
    assert!(!store.name_meeting(id, "Weekly sync", Calendar).unwrap());
    store.forget_calendar_title(id, "Nope").unwrap();
    assert_eq!(title(), "New note");
}

#[test]
fn a_note_keeps_its_event_until_told_otherwise() {
    let store = Store::open_in_memory().unwrap();
    let note = store.create_meeting("Weekly sync").unwrap().id;
    assert_eq!(store.event(note).unwrap(), (None, false));
    store
        .link_event(note, &event("abc_1", "abc"), false)
        .unwrap();
    let dana = store.upsert_person("Dana", Some("d@x.test"), None).unwrap();
    store.add_attendee(note, dana.id).unwrap();
    assert_eq!(
        store.event(note).unwrap(),
        (Some(event("abc_1", "abc")), false)
    );
    assert_eq!(store.linked_notes().unwrap(), [(note, "abc_1".to_string())]);

    let next = store.create_meeting("Weekly sync").unwrap().id;
    store
        .link_event(next, &event("abc_2", "abc"), true)
        .unwrap();
    let previous = |id| store.previous_in_series(id, "abc").unwrap().map(|m| m.id);
    assert_eq!((previous(next), previous(note)), (Some(note), None));

    store.unlink_event(note).unwrap();
    assert_eq!(store.event(note).unwrap(), (None, true));
    assert!(store.attendees(note).unwrap().is_empty());
    assert_eq!(previous(next), None);
}

#[test]
fn notes_link_to_calendar_events_and_reuse_the_series_template() {
    let store = Store::open_in_memory().unwrap();
    let last = store.create_meeting("Weekly sync").unwrap().id;
    store
        .link_event(last, &event("abc_20261214T150000Z", "abc"), false)
        .unwrap();
    store.set_meeting_template(last, Some("standup")).unwrap();
    // Same prefix, another series.
    let other = store.create_meeting("Other").unwrap().id;
    store
        .link_event(other, &event("abcd_20261215T150000Z", "abcd"), false)
        .unwrap();

    let next = store.create_meeting("Weekly sync").unwrap().id;
    store
        .link_event(next, &event("abc_20261221T150000Z", "abc"), false)
        .unwrap();
    let template = |id| store.get_meeting(id).unwrap().unwrap().meeting.template_id;
    assert_eq!(template(next).as_deref(), Some("standup"));
    assert_eq!(template(other), None);

    assert_eq!(
        store.note_for_event("abc_20261221T150000Z").unwrap(),
        Some(next)
    );
    store.trash(next).unwrap();
    assert_eq!(store.note_for_event("abc_20261221T150000Z").unwrap(), None);
}

#[test]
fn an_email_only_attendee_keeps_their_known_name() {
    let store = Store::open_in_memory().unwrap();
    store
        .upsert_person("Ada", Some("ada@example.com"), None)
        .unwrap();
    let p = store
        .upsert_person(
            "Ada@example.com",
            Some("ada@example.com"),
            Some("example.com"),
        )
        .unwrap();
    assert_eq!(p.name, "Ada");
    assert_eq!(p.company_domain.as_deref(), Some("example.com"));
}

/// A system-audio line said by the voice `label`.
fn said(meeting: MeetingId, label: &str, start: u64) -> TranscriptSegment {
    TranscriptSegment {
        speaker: Some(label.into()),
        ..segment(meeting, Channel::System, start, "hello there")
    }
}

fn names(store: &Store, id: MeetingId) -> Vec<String> {
    let t = store.transcript(id).unwrap();
    t.iter().map(|s| s.who().to_string()).collect()
}

#[test]
fn one_guest_and_one_voice_is_that_guest() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("1:1").unwrap();
    store.append_segment(&said(m.id, "speaker_0", 0)).unwrap();
    store
        .append_segment(&segment(m.id, Channel::Mic, 500, "hi"))
        .unwrap();
    assert_eq!(names(&store, m.id), ["Them", "Me"], "nobody invited");

    let dana = store
        .upsert_person("dana.scully@acme.com", Some("dana.scully@acme.com"), None)
        .unwrap();
    store.add_attendee(m.id, dana.id).unwrap();
    assert_eq!(names(&store, m.id), ["Dana Scully", "Me"]);
    assert!(!store.speakers(m.id).unwrap()[0].named, "it's a guess");
    assert_eq!(store.transcript(m.id).unwrap()[0].person_id, Some(dana.id));

    // Numbering starts over after Resume; it's still one voice.
    store
        .append_segment(&said(m.id, "speaker_0@9000", 9_000))
        .unwrap();
    assert_eq!(names(&store, m.id), ["Dana Scully", "Me", "Dana Scully"]);

    // Someone else is on the call too: no more guessing.
    store
        .append_segment(&said(m.id, "speaker_1@9000", 10_000))
        .unwrap();
    assert_eq!(
        names(&store, m.id),
        ["Speaker 1", "Me", "Speaker 2", "Speaker 3"]
    );
}

#[test]
fn several_guests_are_never_guessed() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    for n in ["Ada", "Dana"] {
        let p = store.upsert_person(n, None, None).unwrap();
        store.add_attendee(m.id, p.id).unwrap();
    }
    store.append_segment(&said(m.id, "speaker_0", 0)).unwrap();
    assert_eq!(names(&store, m.id), ["Them"]);
}

#[test]
fn naming_a_speaker_covers_the_whole_meeting_and_can_be_undone() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    for (label, at) in [("speaker_0", 0), ("speaker_1", 1_000), ("speaker_0", 2_000)] {
        store.append_segment(&said(m.id, label, at)).unwrap();
    }
    let ada = store.person_named(" Ada ").unwrap();
    store.name_speaker(m.id, "speaker_0", Some(ada.id)).unwrap();
    assert_eq!(names(&store, m.id), ["Ada", "Speaker 2", "Ada"]);
    // Lines that arrive later too.
    store
        .append_segment(&said(m.id, "speaker_0", 3_000))
        .unwrap();
    assert_eq!(names(&store, m.id)[3], "Ada");
    // Named people count as having been there.
    assert_eq!(store.attendees(m.id).unwrap()[0].id, ada.id);
    assert_eq!(store.people().unwrap()[0].1, 1);

    // One person split in two: give both the same name, in any case.
    assert_eq!(store.person_named("ada").unwrap().id, ada.id);
    store.name_speaker(m.id, "speaker_1", Some(ada.id)).unwrap();
    assert_eq!(names(&store, m.id), ["Ada"; 4]);

    // A typo, corrected: the wrong name is gone.
    let typo = store.person_named("Danna").unwrap();
    store
        .name_speaker(m.id, "speaker_1", Some(typo.id))
        .unwrap();
    let dana = store.person_named("Dana").unwrap();
    store
        .name_speaker(m.id, "speaker_1", Some(dana.id))
        .unwrap();
    let known: Vec<String> = store
        .people()
        .unwrap()
        .into_iter()
        .map(|p| p.0.name)
        .collect();
    assert_eq!(known, ["Ada", "Dana"]);

    store.name_speaker(m.id, "speaker_0", None).unwrap();
    assert_eq!(names(&store, m.id)[..2], ["Speaker 1", "Dana"]);
}

#[test]
fn one_voice_keeps_its_name_after_resume() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Call").unwrap();
    store.append_segment(&said(m.id, "speaker_0", 0)).unwrap();
    let sam = store.person_named("Sam").unwrap();
    store.name_speaker(m.id, "speaker_0", Some(sam.id)).unwrap();
    store
        .append_segment(&said(m.id, "speaker_0@9000", 9_000))
        .unwrap();
    assert_eq!(names(&store, m.id), ["Sam", "Sam"]);
    store.name_speaker(m.id, "speaker_0@9000", None).unwrap();
    assert_eq!(names(&store, m.id), ["Them", "Them"], "undone for both");
}

#[test]
fn a_voice_the_meeting_app_named_late_has_that_name_on_every_line() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    let ada = notabo_core::name_label("Ada");
    for (label, at) in [
        ("speaker_0", 0),
        ("speaker_1", 1_000),
        (ada.as_str(), 2_000),
    ] {
        store.append_segment(&said(m.id, label, at)).unwrap();
    }
    assert_eq!(names(&store, m.id), ["Speaker 1", "Speaker 2", "Ada"]);

    store.link_speaker(m.id, "speaker_0", Some("Ada")).unwrap();
    // The other voice keeps its number.
    assert_eq!(names(&store, m.id), ["Ada", "Speaker 2", "Ada"]);
    assert_eq!(store.who_spoke().unwrap()[&m.id], ["Ada"], "one person");
    assert!(!store.speakers(m.id).unwrap()[0].named, "it's a guess");

    // It was two people after all.
    store.link_speaker(m.id, "speaker_0", None).unwrap();
    assert_eq!(names(&store, m.id), ["Speaker 1", "Speaker 2", "Ada"]);
}

#[test]
fn a_name_from_the_user_covers_linked_voices_but_is_never_replaced() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    let ada = notabo_core::name_label("Ada");
    for (label, at) in [("speaker_0", 0), ("speaker_1", 1_000)] {
        store.append_segment(&said(m.id, label, at)).unwrap();
    }
    let sam = store.person_named("Sam").unwrap();
    store.name_speaker(m.id, "speaker_1", Some(sam.id)).unwrap();
    store.link_speaker(m.id, "speaker_0", Some("Ada")).unwrap();
    store.link_speaker(m.id, "speaker_1", Some("Ada")).unwrap();
    assert_eq!(names(&store, m.id), ["Ada", "Sam"]);

    // Correcting Ada also covers her lines that come later with her name,
    // and leaves Sam alone.
    let countess = store.person_named("The Countess").unwrap();
    store
        .name_speaker(m.id, "speaker_0", Some(countess.id))
        .unwrap();
    store.append_segment(&said(m.id, &ada, 2_000)).unwrap();
    assert_eq!(names(&store, m.id), ["The Countess", "Sam", "The Countess"]);
    assert_eq!(store.who_spoke().unwrap()[&m.id], ["The Countess", "Sam"]);
    store.name_speaker(m.id, &ada, None).unwrap();
    assert_eq!(
        names(&store, m.id),
        ["Ada", "Sam", "Ada"],
        "undone for both"
    );
}

#[test]
fn names_from_the_meeting_app_are_used_until_the_user_says_otherwise() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    // One guest is invited, but someone else is talking: the app's name wins.
    let sam = store.person_named("Sam").unwrap();
    store.add_attendee(m.id, sam.id).unwrap();
    let ada = notabo_core::name_label("Ada Lovelace");
    store.append_segment(&said(m.id, &ada, 0)).unwrap();
    assert_eq!(names(&store, m.id), ["Ada Lovelace"]);
    assert!(!store.speakers(m.id).unwrap()[0].named);

    // A voice without a name isn't assumed to be Ada or the guest, and
    // numbers only count the voices without names.
    store
        .append_segment(&said(m.id, "speaker_1", 1_000))
        .unwrap();
    assert_eq!(names(&store, m.id), ["Ada Lovelace", "Speaker 1"]);

    let countess = store.person_named("The Countess").unwrap();
    store.name_speaker(m.id, &ada, Some(countess.id)).unwrap();
    store.append_segment(&said(m.id, &ada, 2_000)).unwrap();
    assert_eq!(
        names(&store, m.id),
        ["The Countess", "Speaker 1", "The Countess"]
    );
    store.name_speaker(m.id, &ada, None).unwrap();
    assert_eq!(names(&store, m.id)[0], "Ada Lovelace");
}

#[test]
fn who_spoke_lists_each_named_voice_once() {
    let store = Store::open_in_memory().unwrap();
    let m = store.create_meeting("Team").unwrap();
    store
        .append_segment(&segment(m.id, Channel::Mic, 0, "Hello"))
        .unwrap();
    let bo = notabo_core::name_label("Bo");
    for (label, at) in [("speaker_4", 1_000), (&bo, 2_000), ("speaker_7", 59_000)] {
        store.append_segment(&said(m.id, label, at)).unwrap();
    }
    let who = |id| store.who_spoke().unwrap().remove(&id);
    assert_eq!(who(m.id).unwrap(), ["Bo"], "the others have no name yet");

    let ada = store.person_named("Ada").unwrap();
    for label in ["speaker_4", "speaker_7"] {
        store.name_speaker(m.id, label, Some(ada.id)).unwrap();
    }
    assert_eq!(who(m.id).unwrap(), ["Ada", "Bo"]);

    store.trash(m.id).unwrap();
    assert_eq!(who(m.id), None);
}

#[test]
fn finds_the_meetings_a_question_is_about() {
    let store = Store::open_in_memory().unwrap();
    let make = |title: &str, text: &str| {
        let m = store.create_meeting(title).unwrap();
        if !text.is_empty() {
            store
                .append_segment(&segment(m.id, Channel::System, 0, text))
                .unwrap();
        }
        m.id
    };
    let acme = make("Acme", "The renewal price is too high");
    let other = make("Globex", "Our price is fine");
    let quiet = make("Nothing said", "");
    let find = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        store.mentioning(&words, 5).unwrap()
    };
    // Other forms of a word count, and matching more of the question comes first.
    assert_eq!(find(&["renewals", "price"]), [acme]);
    assert_eq!(find(&["price"]), [other, acme]);
    assert!(find(&["\" OR *", "%"]).is_empty());

    // People: on the guest list, named as a voice, or named by the meeting app.
    let dana = store.upsert_person("Dana Reed", None, None).unwrap();
    store
        .name_speaker(other, "speaker_1", Some(dana.id))
        .unwrap();
    store
        .append_segment(&said(acme, &notabo_core::name_label("Luis Ortega"), 5_000))
        .unwrap();
    assert_eq!(find(&["dana"]), [other]);
    assert_eq!(find(&["ortega"]), [acme]);

    // By date: only meetings with something in them.
    let all = store.meetings_between(None, None, 9).unwrap();
    assert!(all.len() == 2 && !all.contains(&quiet));
    let later = chrono::Utc::now() + chrono::Duration::hours(1);
    assert!(
        store
            .meetings_between(Some(later), None, 9)
            .unwrap()
            .is_empty()
    );
    store.trash(acme).unwrap();
    assert!(find(&["renewal"]).is_empty());
}

#[test]
fn how_posting_the_consent_message_went_is_kept_until_the_note_is_deleted() {
    let store = Store::open_in_memory().unwrap();
    let id = store.create_meeting("Call").unwrap().id;
    assert_eq!(store.consent_post(id).unwrap(), None);
    let why = "The tab isn't in front.";
    store
        .save_consent_post(id, "Google Meet", false, Some(why))
        .unwrap();
    assert_eq!(
        store.consent_post(id).unwrap(),
        Some((false, Some(why.into())))
    );
    store
        .save_consent_post(id, "Google Meet", true, None)
        .unwrap();
    assert_eq!(store.consent_post(id).unwrap(), Some((true, None)));
    store.trash(id).unwrap();
    store.empty_trash().unwrap();
    assert_eq!(store.consent_post(id).unwrap(), None);
}

fn exchange(question: &str, about: &[MeetingId]) -> LibraryExchange {
    let meetings: Vec<_> = about
        .iter()
        .map(|id| serde_json::json!({ "id": id, "title": "Garden" }))
        .collect();
    LibraryExchange {
        question: question.into(),
        label: None,
        answer: "Tulips [T1]".into(),
        cites: serde_json::json!({ "1": { "meeting_id": about[0], "title": "Garden", "span": [0, 300] } }),
        meetings: meetings.into(),
    }
}

#[test]
fn chats_about_all_meetings_are_kept_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.db");
    let id = Uuid::now_v7();
    let (first, second) = {
        let store = Store::open(&path).unwrap();
        let first = store
            .append_library_exchange(None, &exchange("What about tulips?", &[id]))
            .unwrap()
            .unwrap();
        let mut recipe = exchange("The whole prompt", &[id]);
        recipe.label = Some("/weekly-recap".into());
        let second = store
            .append_library_exchange(None, &recipe)
            .unwrap()
            .unwrap();
        // Carrying on with the first makes it the latest, under the same name.
        let same = store
            .append_library_exchange(Some(first), &exchange("And roses?", &[id]))
            .unwrap();
        assert_eq!(same, Some(first));
        (first, second)
    };

    let store = Store::open(&path).unwrap();
    let titles = |s: &Store| -> Vec<String> {
        s.library_chats()
            .unwrap()
            .into_iter()
            .map(|c| c.title)
            .collect()
    };
    assert_eq!(titles(&store), ["What about tulips?", "/weekly-recap"]);
    let kept = store.library_chat(first).unwrap();
    assert_eq!(
        kept,
        [
            exchange("What about tulips?", &[id]),
            exchange("And roses?", &[id])
        ]
    );

    store.delete_library_chat(first).unwrap();
    assert_eq!(titles(&store), ["/weekly-recap"]);
    assert!(store.library_chat(first).unwrap().is_empty());
    assert_eq!(store.library_chat(second).unwrap().len(), 1);
    // An answer that arrives after its chat was deleted doesn't bring it back.
    let late = store.append_library_exchange(Some(first), &exchange("Late", &[id]));
    assert_eq!(late.unwrap(), None);
    assert_eq!(titles(&store), ["/weekly-recap"]);
}

#[test]
fn deleting_a_meeting_for_good_deletes_the_answers_that_drew_on_it() {
    let store = Store::open_in_memory().unwrap();
    let gone = meeting_at("Gone", Utc::now());
    let stays = meeting_at("Stays", Utc::now());
    store.insert_meeting(&gone).unwrap();
    store.insert_meeting(&stays).unwrap();
    let mixed = store
        .append_library_exchange(None, &exchange("Keep", &[stays.id]))
        .unwrap()
        .unwrap();
    store
        .append_library_exchange(Some(mixed), &exchange("Both", &[stays.id, gone.id]))
        .unwrap();
    store
        .append_library_exchange(None, &exchange("Only gone", &[gone.id]))
        .unwrap();

    store.trash(gone.id).unwrap();
    assert_eq!(
        store.library_chats().unwrap().len(),
        2,
        "trash can be undone"
    );
    store.purge(gone.id).unwrap();
    let left = store.library_chats().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, mixed);
    assert_eq!(
        store.library_chat(mixed).unwrap(),
        [exchange("Keep", &[stays.id])]
    );
}

#[test]
fn lists_say_where_a_meeting_was_and_who_was_in_it() {
    let store = Store::open_in_memory().unwrap();
    let note = store.create_meeting("Garden").unwrap();
    let event: notabo_core::event::Event = serde_json::from_value(serde_json::json!({
        "id": "e1", "title": "Garden", "start": Utc::now(), "end": Utc::now(),
        "platform": "google_meet",
        "attendees": [
            { "name": "Ada", "email": "ada@example.com", "reply": "accepted" },
            { "name": "Bo", "email": "bo@example.com", "reply": "declined" },
            { "name": null, "email": "sam.lee@example.com", "reply": "none" },
        ],
    }))
    .unwrap();
    store.link_event(note.id, &event, false).unwrap();
    let platform = || store.list_meetings(1, 0).unwrap()[0].platform;
    assert_eq!(platform(), Some(MeetingPlatform::GoogleMeet), "as planned");
    store.set_platform(note.id, MeetingPlatform::Zoom).unwrap();
    assert_eq!(platform(), Some(MeetingPlatform::Zoom), "as detected");
    assert_eq!(store.who_was_in().unwrap()[&note.id], ["Ada", "Sam Lee"]);
    assert!(store.who_spoke().unwrap().is_empty());
}

#[test]
fn a_guest_heard_by_first_name_is_listed_once() {
    let store = Store::open_in_memory().unwrap();
    let note = store.create_meeting("Garden").unwrap();
    let sam = notabo_core::name_label("Sam");
    store.append_segment(&said(note.id, &sam, 0)).unwrap();
    let guest = |name: &str| serde_json::json!({ "name": name, "email": format!("{}@example.com", name.replace(' ', ".")), "reply": "accepted" });
    let event: notabo_core::event::Event = serde_json::from_value(serde_json::json!({
        "id": "e1", "title": "Garden", "start": Utc::now(), "end": Utc::now(),
        "attendees": [guest("Sam Lee"), guest("Sam Roy"), guest("Samira Oz")],
    }))
    .unwrap();
    store.link_event(note.id, &event, false).unwrap();
    assert_eq!(
        store.who_was_in().unwrap()[&note.id],
        ["Sam", "Sam Roy", "Samira Oz"]
    );
}
