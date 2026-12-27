//! Contract test between the TypeScript wrappers (`src/lib/*.ts`) and the Rust
//! commands: every `invoke("command", { args })` in them is sent, with exactly those
//! argument names, to the real command handlers (Tauri mock runtime, in-memory
//! store). A renamed command or argument on either side fails here instead of
//! only in the built app.

use notabo_store::Store;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

const WRAPPERS: &[&str] = &[
    include_str!("../../src/lib/store.ts"),
    include_str!("../../src/lib/settings.ts"),
    include_str!("../../src/lib/recording.ts"),
    include_str!("../../src/lib/notes.ts"),
    include_str!("../../src/lib/templates.ts"),
    include_str!("../../src/lib/chat.ts"),
    include_str!("../../src/lib/recipes.ts"),
    include_str!("../../src/lib/detect.ts"),
    include_str!("../../src/lib/overlay.ts"),
    include_str!("../../src/lib/recordings.ts"),
    include_str!("../../src/lib/calendar.ts"),
    include_str!("../../src/lib/speakers.ts"),
];

/// `(command, argument names)` for each `invoke<…>("command", { a, b })`.
fn invocations() -> Vec<(String, Vec<String>)> {
    WRAPPERS
        .iter()
        .flat_map(|ts| ts.split("invoke<").skip(1))
        .map(|rest| {
            let call = &rest[rest.find("(\"").expect("invoke(\"command\"") + 2..];
            let cmd = call[..call.find('"').unwrap()].to_string();
            let close = call.find(')').unwrap();
            let args = match call[..close].find('{') {
                Some(open) => call[open + 1..call[..close].find('}').unwrap()]
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect(),
                None => Vec::new(),
            };
            (cmd, args)
        })
        .collect()
}

fn app() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = super::with_commands(mock_builder())
        .manage(super::commands::Db::new(Ok(
            Store::open_in_memory().unwrap()
        )))
        .manage::<super::secrets::Secrets>(Box::new(super::secrets::Memory::default()))
        .manage(super::secrets::CalendarSecret(Box::new(
            super::secrets::Memory::default(),
        )))
        .manage(super::calendar::Calendar::default())
        .manage(super::reminder::Reminder::default())
        .manage(super::commands::DevEnv::default())
        .manage(super::commands::Recorder::default())
        .manage(super::detect::Detected::default())
        .manage(super::detect::Ending::default())
        .manage(super::recordings::Recordings(Some(
            std::env::temp_dir().join("notabo-contract-recordings"),
        )))
        .manage(super::consent::Posts::default())
        .manage(super::overlay::Overlay::default())
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, webview)
}

fn call(webview: &WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(webview, request).map(|b| b.deserialize::<Value>().unwrap())
}

#[test]
fn store_ts_matches_the_rust_commands() {
    let calls = invocations();
    assert!(calls.len() >= 17, "parsed only {calls:?}");
    let (_app, webview) = app();

    // Create first, so commands that take an id have a real one.
    let created = call(
        &webview,
        "create_meeting",
        json!({ "title": "Contract test" }),
    )
    .unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    let settings = call(&webview, "get_settings", json!({})).unwrap()["settings"].clone();
    let sample = |arg: &str| match arg {
        "settings" => settings.clone(),
        "id" => json!(id),
        "title" => json!("Renamed"),
        "notes" => json!("pricing notes"),
        "query" => json!("pricing"),
        "limit" => json!(10),
        "offset" => json!(0),
        "paused" | "takeNotes" => json!(true),
        "areas" => json!([{ "x": 0, "y": 0, "w": 44, "h": 78 }]),
        "template" => {
            json!({ "id": "", "name": "Mine", "instructions": "Bullets", "built_in": false })
        }
        "templateId" => json!("standup"),
        "label" => json!("speaker_0"),
        // Not Google Meet, whose logo comes from the web.
        "of" => json!("safari"),
        "person" | "event" => Value::Null,
        "name" => json!("Sam"),
        "question" => json!("What did I miss?"),
        "recipeCommand" => json!("action-items"),
        "run" => json!(1),
        "history" => json!([["user", "Hi"]]),
        "previous" => json!([id]),
        "chatId" => json!(id),
        "recipe" => json!({ "id": "", "slash_command": "/my-recap", "name": "My recap",
                            "prompt": "Recap", "scope": "single_meeting", "built_in": false }),
        "blocks" => json!([{ "text": "- a", "ai_generated": true, "sources": [] }]),
        other => panic!("store.ts sends `{other}`: add a sample value for it here"),
    };

    // Trash and empty-trash last, so earlier calls still find the meeting.
    let order = |cmd: &str| match cmd {
        "trash_meeting" => 1,
        "restore_meeting" => 2,
        "empty_trash" => 3,
        _ => 0,
    };
    let mut calls = calls;
    calls.sort_by_key(|(cmd, _)| order(cmd));
    for (cmd, args) in &calls {
        // Recording needs a speech model, a mic and a running session; here each
        // must fail with a readable message rather than a missing command.
        if let Some(expect) = match cmd.as_str() {
            // By default it transcribes on this Mac, and there's no model here.
            "start_recording" | "take_notes_for_detected" => Some("choose Deepgram in Settings"),
            "enhance_notes" | "ask_meeting" => Some("server"),
            // The sample recipe is for a single note.
            "ask_library" => Some("one meeting"),
            "pause_recording" | "stop_recording" | "discard_recording" | "open_recording_note" => {
                Some("Nothing is recording")
            }
            "reveal_recording" => Some("no saved audio"),
            _ => None,
        } {
            let body = Value::Object(args.iter().map(|a| (a.clone(), sample(a))).collect());
            let err = call(&webview, cmd, body).unwrap_err();
            assert!(err.as_str().unwrap().contains(expect), "{cmd}: {err}");
            continue;
        }
        if cmd == "join_reminder" {
            let err = call(&webview, cmd, json!({ "takeNotes": true })).unwrap_err();
            assert!(err.as_str().unwrap().contains("coming up"), "{err}");
            continue;
        }
        if cmd == "open_event" {
            let err = call(&webview, cmd, json!({ "id": "gone" })).unwrap_err();
            assert!(err.as_str().unwrap().contains("calendar"), "{err}");
            continue;
        }
        if cmd == "sign_in_with_google" || cmd == "connect_calendar" {
            // Needs a server and a browser; here it must fail cleanly.
            let err = call(&webview, cmd, json!({})).unwrap_err();
            assert!(err.as_str().unwrap().contains("server URL"), "{err}");
            continue;
        }
        let body = Value::Object(args.iter().map(|a| (a.clone(), sample(a))).collect());
        if let Err(e) = call(&webview, cmd, body.clone()) {
            panic!("store.ts call {cmd}({body}) failed in Rust: {e}");
        }
    }
}

#[test]
fn round_trip_through_ipc() {
    let (_app, webview) = app();
    let m = call(
        &webview,
        "create_meeting",
        json!({ "title": "Acme renewal" }),
    )
    .unwrap();
    let id = m["id"].clone();
    call(
        &webview,
        "set_raw_notes",
        json!({ "id": id, "notes": "pricing too high" }),
    )
    .unwrap();

    let hits = call(&webview, "search", json!({ "query": "pric", "limit": 5 })).unwrap();
    assert_eq!(hits[0]["meeting_id"], id);
    assert_eq!(hits[0]["field"], "notes");

    let record = call(&webview, "get_meeting", json!({ "id": id })).unwrap();
    assert_eq!(record["raw_notes"], "pricing too high");
    assert_eq!(record["meeting"]["title"], "Acme renewal");

    call(&webview, "trash_meeting", json!({ "id": id })).unwrap();
    let list = call(
        &webview,
        "list_meetings",
        json!({ "limit": 10, "offset": 0 }),
    )
    .unwrap();
    assert_eq!(list, json!([]));
    assert_eq!(
        call(&webview, "list_trash", json!({})).unwrap()[0]["id"],
        id
    );

    // Errors reach the UI as a readable message.
    let missing = uuid::Uuid::nil().to_string();
    let err = call(
        &webview,
        "rename_meeting",
        json!({ "id": missing, "title": "x" }),
    )
    .unwrap_err();
    assert!(err.as_str().unwrap().contains("not found"), "{err}");
}
