//! Live smoke test: asks questions about a made-up meeting through a
//! Notabo server. Never point it at real meeting content.
//!
//! NOTABO_SERVER_URL=http://127.0.0.1:8787 NOTABO_TOKEN=… \
//!   cargo run -p notabo-llm --example chat_smoke [model]

use notabo_core::{Channel, MeetingId, TranscriptSegment};
use notabo_llm::{Client, chat};

#[tokio::main]
async fn main() {
    let url = std::env::var("NOTABO_SERVER_URL").expect("NOTABO_SERVER_URL");
    let token = std::env::var("NOTABO_TOKEN").expect("NOTABO_TOKEN");
    let model = std::env::args()
        .nth(1)
        .unwrap_or_else(|| notabo_core::DEFAULT_CHAT_MODEL.into());
    let lines = [
        (
            Channel::System,
            "Thanks for joining. Let's go over the Q3 launch of the reading app.",
        ),
        (
            Channel::Mic,
            "Sure. Where are we on the onboarding redesign?",
        ),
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
    ];
    let transcript: Vec<TranscriptSegment> = lines
        .iter()
        .enumerate()
        .map(|(i, (channel, text))| TranscriptSegment {
            meeting_id: MeetingId::nil(),
            channel: *channel,
            speaker: None,
            person_id: None,
            name: None,
            start_ms: i as u64 * 6_000,
            end_ms: i as u64 * 6_000 + 5_000,
            text: (*text).into(),
            is_final: true,
        })
        .collect();
    let mut history: Vec<(String, String)> = Vec::new();
    for question in [
        "What did I miss?",
        "When does the onboarding redesign ship, and what do I owe?",
    ] {
        let (messages, spans) = chat::prompt(&chat::Input {
            calendar: None,
            title: "Q3 launch sync",
            raw_notes: "onboarding redesign status",
            enhanced: None,
            transcript: &transcript,
            history: &history,
            question,
            live: true,
        });
        let started = std::time::Instant::now();
        let mut rx = Client::new(&url, token.clone())
            .stream_chat(&model, &messages)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let (mut text, mut first) = (String::new(), None);
        while let Some(d) = rx.recv().await {
            first.get_or_insert_with(|| started.elapsed());
            text.push_str(&d.unwrap_or_else(|e| panic!("{e}")));
        }
        println!(
            "Q: {question}  ({model}, first token {first:?}, total {:?})",
            started.elapsed()
        );
        println!("{text}");
        println!("cited: {:?}\n", chat::cited(&text, &spans));
        history.push(("user".into(), question.into()));
        history.push(("assistant".into(), text));
    }
}
