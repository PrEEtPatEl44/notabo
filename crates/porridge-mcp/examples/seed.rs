//! Writes a made-up meeting database for trying the MCP server by hand:
//! `cargo run -p porridge-mcp --example seed -- /tmp/demo.db`
use porridge_core::{Channel, TranscriptSegment};
fn main() {
    let path = std::env::args().nth(1).expect("path to a new .db");
    let s = porridge_store::Store::open(&path).unwrap();
    let m = s.create_meeting("Q3 launch sync").unwrap();
    s.set_raw_notes(m.id, "onboarding redesign status\nannouncement email - me")
        .unwrap();
    for (i, (ch, text)) in [
        (
            Channel::System,
            "Design is done, engineering starts Monday, target is August 15th.",
        ),
        (
            Channel::Mic,
            "Great. I'll draft the announcement email by Friday.",
        ),
        (
            Channel::System,
            "Please also loop in support so they can update the help articles.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        s.append_segment(&TranscriptSegment {
            meeting_id: m.id,
            channel: ch,
            speaker: None,
            person_id: None,
            name: None,
            start_ms: i as u64 * 6_000,
            end_ms: i as u64 * 6_000 + 5_000,
            text: text.into(),
            is_final: true,
        })
        .unwrap();
    }
    let p = s
        .upsert_person("Sam Rivera", Some("sam@example.com"), None)
        .unwrap();
    s.add_attendee(m.id, p.id).unwrap();
    s.create_meeting("Hiring sync").unwrap();
    println!("seeded {path}");
}
