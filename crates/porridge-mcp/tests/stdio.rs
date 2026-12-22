//! Drives the real `porridge-mcp` binary over stdio with raw JSON-RPC, the way
//! Claude Code does, against a database the "app" keeps writing to.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use porridge_core::{Channel, TranscriptSegment};
use porridge_store::Store;
use serde_json::{Value, json};

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Mcp {
    fn start(db: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_porridge-mcp"))
            .arg("--db")
            .arg(db)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Self {
            child,
            stdin,
            out,
            next: 0,
        };
        let init = mcp.request(
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" } }),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "porridge", "{init}");
        mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }

    fn send(&mut self, msg: Value) {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(
                self.out.read_line(&mut line).unwrap() > 0,
                "server closed stdout"
            );
            let msg: Value = serde_json::from_str(&line).unwrap();
            if msg["id"] == json!(id) {
                return msg;
            }
        }
    }

    /// Calls a tool and returns its text, or the error message.
    fn call(&mut self, name: &str, args: Value) -> Result<String, String> {
        let r = self.request("tools/call", json!({ "name": name, "arguments": args }));
        if let Some(e) = r.get("error") {
            return Err(e["message"].as_str().unwrap_or_default().to_string());
        }
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if r["result"]["isError"] == json!(true) {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn seg(
    m: porridge_core::MeetingId,
    channel: Channel,
    start_ms: u64,
    text: &str,
) -> TranscriptSegment {
    TranscriptSegment {
        meeting_id: m,
        channel,
        speaker: None,
        person_id: None,
        name: None,
        start_ms,
        end_ms: start_ms + 2_000,
        text: text.into(),
        is_final: true,
    }
}

#[test]
fn claude_can_find_and_read_meetings() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("porridge.db");
    let app = Store::open(&db).unwrap();
    let m = app.create_meeting("Acme renewal").unwrap();
    app.set_raw_notes(m.id, "pricing is the blocker").unwrap();
    app.append_segment(&seg(
        m.id,
        Channel::System,
        0,
        "We need a decision on the renewal by Friday.",
    ))
    .unwrap();
    app.append_segment(&seg(
        m.id,
        Channel::Mic,
        3_000,
        "Pricing is my main question.",
    ))
    .unwrap();
    let ada = app
        .upsert_person(
            "Ada Lovelace",
            Some("ada@acme.example"),
            Some("acme.example"),
        )
        .unwrap();
    app.add_attendee(m.id, ada.id).unwrap();
    app.create_meeting("Team retro").unwrap();

    let mut mcp = Mcp::start(&db);

    let tools = mcp.request("tools/list", json!({}));
    let mut names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "get_meeting_transcript",
            "get_meetings",
            "list_meetings",
            "list_people",
            "search_meetings"
        ]
    );

    let list = mcp.call("list_meetings", json!({})).unwrap();
    assert!(
        list.contains("Acme renewal") && list.contains("Team retro"),
        "{list}"
    );
    assert!(
        list.contains(&format!("porridge://meeting/{}", m.id)),
        "{list}"
    );

    let hits = mcp
        .call("search_meetings", json!({ "query": "decision friday" }))
        .unwrap();
    assert!(
        hits.contains("Acme renewal") && hits.contains("[decision]"),
        "{hits}"
    );
    assert!(!hits.contains("Team retro"), "{hits}");
    let by_person = mcp
        .call("search_meetings", json!({ "participant": "ada@acme" }))
        .unwrap();
    assert!(
        by_person.contains("Acme renewal") && !by_person.contains("Team retro"),
        "{by_person}"
    );

    let full = mcp
        .call("get_meetings", json!({ "meeting_ids": [m.id.to_string()] }))
        .unwrap();
    assert!(
        full.contains("Ada Lovelace <ada@acme.example>") && full.contains("pricing is the blocker"),
        "{full}"
    );

    let t = mcp
        .call(
            "get_meeting_transcript",
            json!({ "meeting_id": format!("porridge://meeting/{}", m.id) }),
        )
        .unwrap();
    assert!(
        // One guest and one voice: that's who it is.
        t.contains("[00:00] Ada Lovelace: We need a decision") && t.contains("[00:03] Me: Pricing"),
        "{t}"
    );

    let people = mcp.call("list_people", json!({ "query": "acme" })).unwrap();
    assert!(
        people.contains("Ada Lovelace") && people.contains("1 meeting"),
        "{people}"
    );

    // The app keeps writing while the server runs; the next call sees it.
    app.create_meeting("Launch sync").unwrap();
    assert!(
        mcp.call("list_meetings", json!({}))
            .unwrap()
            .contains("Launch sync")
    );

    // Bad input is a readable error, not a crash.
    let err = mcp
        .call("list_meetings", json!({ "from_date": "last week" }))
        .unwrap_err();
    assert!(err.contains("2026-12-18"), "{err}");
    assert!(
        mcp.call("get_meetings", json!({ "meeting_ids": ["nope"] }))
            .unwrap_err()
            .contains("isn't a meeting ID")
    );
    assert!(
        mcp.call("list_meetings", json!({})).is_ok(),
        "still serving after errors"
    );
}

#[test]
fn explains_a_missing_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut mcp = Mcp::start(&dir.path().join("none.db"));
    let err = mcp.call("list_meetings", json!({})).unwrap_err();
    assert!(err.contains("open the Porridge app once"), "{err}");
}
