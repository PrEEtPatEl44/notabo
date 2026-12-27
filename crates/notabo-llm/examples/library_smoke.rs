//! Live smoke test: asks questions across made-up meetings through a
//! Notabo server. Never point it at real meeting content.
//!
//! NOTABO_SERVER_URL=http://127.0.0.1:8787 NOTABO_TOKEN=… \
//!   cargo run -p notabo-llm --example library_smoke [model]

use notabo_core::{Channel, MeetingId, NoteBlock, SourceRef, TranscriptSegment};
use notabo_llm::{
    Client, chat,
    library::{Input, Meeting, prompt, words},
};

#[tokio::main]
async fn main() {
    let url = std::env::var("NOTABO_SERVER_URL").expect("NOTABO_SERVER_URL");
    let token = std::env::var("NOTABO_TOKEN").expect("NOTABO_TOKEN");
    let model = std::env::args()
        .nth(1)
        .unwrap_or_else(|| notabo_core::DEFAULT_CHAT_MODEL.into());
    let notes = |lines: &[(&str, u64)]| -> Vec<NoteBlock> {
        lines
            .iter()
            .map(|(text, at)| NoteBlock {
                text: (*text).into(),
                ai_generated: true,
                sources: vec![SourceRef::Transcript {
                    start_ms: *at,
                    end_ms: at + 1_000,
                }],
            })
            .collect()
    };
    let launch = notes(&[
        ("### Reading app launch", 0),
        ("- Onboarding redesign ships August 15", 12_000),
        ("- Me: draft the announcement email by Friday", 18_000),
    ]);
    let support = notes(&[
        ("### Help articles", 0),
        (
            "- Priya updates the help articles once the email is out",
            4_000,
        ),
        ("- Me: send Priya the new screenshots", 9_000),
    ]);
    let said = [TranscriptSegment {
        meeting_id: MeetingId::nil(),
        channel: Channel::System,
        speaker: None,
        person_id: None,
        name: Some("Priya".into()),
        start_ms: 9_000,
        end_ms: 12_000,
        text: "Could you send me the new screenshots before Thursday?".into(),
        is_final: true,
    }];
    let meetings = [
        Meeting {
            calendar: None,
            id: MeetingId::from_u128(1),
            title: "Q3 launch sync",
            when: "Monday, August 3, 2026, 10:00 AM".into(),
            people: vec!["Luis".into()],
            raw_notes: "",
            enhanced: Some(&launch),
            transcript: &[],
        },
        Meeting {
            calendar: None,
            id: MeetingId::from_u128(2),
            title: "Support handover",
            when: "Tuesday, August 4, 2026, 2:00 PM".into(),
            people: vec!["Priya".into()],
            raw_notes: "",
            enhanced: Some(&support),
            transcript: &said,
        },
    ];
    let mut history: Vec<(String, String)> = Vec::new();
    for question in [
        "What do I owe people?",
        "By when does Priya need the screenshots?",
        "What did we decide about the office move?",
    ] {
        let (messages, places) = prompt(&Input {
            now: "Wednesday, August 5, 2026, 9:00 AM",
            meetings: &meetings,
            words: &words(question),
            history: &history,
            question,
        });
        let started = std::time::Instant::now();
        let mut rx = Client::new(&url, token.clone())
            .stream_chat(&model, &messages)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let mut text = String::new();
        while let Some(d) = rx.recv().await {
            text.push_str(&d.unwrap_or_else(|e| panic!("{e}")));
        }
        println!("Q: {question}  ({model}, {:?})\n{text}", started.elapsed());
        for n in chat::cited(&text, &vec![(0, 0); places.len()]).keys() {
            let p = &places[*n as usize - 1];
            println!("  T{n}: {} {:?}", p.title, p.span);
        }
        println!();
        history.push(("user".into(), question.into()));
        history.push(("assistant".into(), text));
    }
}
