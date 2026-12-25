//! Chat with a meeting: questions answered from its transcript (so far, if
//! it's live) and notes, with `[T#]` citations the app turns into links.

use notabo_core::event::BRIEF_INTRO;
use notabo_core::{NoteBlock, TranscriptSegment};

use crate::Message;
use crate::enhance::number_transcript;

pub struct Input<'a> {
    pub title: &'a str,
    /// What the calendar says about it (`Event::brief`).
    pub calendar: Option<&'a str>,
    pub raw_notes: &'a str,
    pub enhanced: Option<&'a [NoteBlock]>,
    pub transcript: &'a [TranscriptSegment],
    /// Earlier turns, oldest first: (`user` | `assistant`, text).
    pub history: &'a [(String, String)],
    pub question: &'a str,
    /// The meeting is still being recorded.
    pub live: bool,
}

/// How many earlier turns are sent along (the transcript carries the rest).
const HISTORY_TURNS: usize = 12;

/// The messages to send, and the time span of each `T#` line.
pub fn prompt(input: &Input) -> (Vec<Message>, Vec<(u64, u64)>) {
    let (lines, spans) = number_transcript(input.transcript);
    let mut context = format!("Meeting title: {}\n\n", input.title);
    if let Some(calendar) = input.calendar {
        context.push_str(&format!("## Calendar\n{BRIEF_INTRO}\n{calendar}\n"));
    }
    context.push_str("## My notes\n");
    context.push_str(if input.raw_notes.trim().is_empty() {
        "(none)\n"
    } else {
        input.raw_notes.trim()
    });
    if let Some(blocks) = input.enhanced.filter(|b| !b.is_empty()) {
        context.push_str("\n\n## Enhanced notes\n");
        for b in blocks {
            context.push_str(&b.text);
            context.push('\n');
        }
    }
    context.push_str(if input.live {
        "\n## Transcript so far (the meeting is still going)\n"
    } else {
        "\n## Transcript\n"
    });
    context.push_str(&lines);

    let system = format!(
        "You answer the user's (\"Me\") questions about one meeting, using only the meeting \
context below. Be brief and direct; use short Markdown bullets when listing. When you state \
something from the transcript, cite the lines in square brackets right after it, e.g. \
`They agreed to ship Monday [T12,T14]`. Cite only line ids that exist. If the meeting doesn't \
say, answer that it wasn't discussed. You may draft follow-ups (emails, summaries) when asked.\n\n\
{context}"
    );
    let mut messages = vec![Message::system(system)];
    let skip = input.history.len().saturating_sub(HISTORY_TURNS);
    for (role, content) in &input.history[skip..] {
        messages.push(Message {
            role: role.clone(),
            content: content.clone(),
        });
    }
    messages.push(Message::user(input.question));
    (messages, spans)
}

/// The `[T#]` citations in an answer that point at real lines, with their
/// time spans. Accepts `[T3]`, `[T3,T5]` and ranges like `[T3-T5]` / `[T3–5]`.
pub fn cited(answer: &str, spans: &[(u64, u64)]) -> std::collections::BTreeMap<u32, (u64, u64)> {
    let mut out = std::collections::BTreeMap::new();
    for tag in answer
        .split('[')
        .skip(1)
        .filter_map(|t| t.split_once(']'))
        .map(|(t, _)| t)
    {
        for part in tag.split(',') {
            let mut ends = part
                .split(['-', '–'])
                .map(|n| n.trim().trim_start_matches('T').parse::<u32>());
            let (Some(Ok(a)), b) = (ends.next(), ends.next()) else {
                continue;
            };
            let b = match b {
                Some(Ok(b)) if b >= a && b - a < 200 => b,
                None => a,
                _ => continue,
            };
            for n in a..=b {
                if let Some(&span) = (n as usize).checked_sub(1).and_then(|i| spans.get(i)) {
                    out.insert(n, span);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use notabo_core::{Channel, MeetingId};

    #[test]
    fn includes_context_history_and_question() {
        let t = vec![TranscriptSegment {
            meeting_id: MeetingId::nil(),
            channel: Channel::System,
            speaker: None,
            person_id: None,
            name: None,
            start_ms: 1_000,
            end_ms: 3_000,
            text: "ship monday".into(),
            is_final: true,
        }];
        let history: Vec<(String, String)> = (0..20)
            .map(|i| {
                (
                    if i % 2 == 0 { "user" } else { "assistant" }.to_string(),
                    format!("m{i}"),
                )
            })
            .collect();
        let (msgs, spans) = prompt(&Input {
            title: "Sync",
            calendar: Some("> Agenda:\n> Pumps\n"),
            raw_notes: "ask about budget",
            enhanced: None,
            transcript: &t,
            history: &history,
            question: "What did I miss?",
            live: true,
        });
        assert!(msgs[0].content.contains("T1 Them: ship monday"));
        assert!(msgs[0].content.contains("still going"));
        assert!(msgs[0].content.contains("> Pumps\n\n## My notes"));
        assert!(msgs[0].content.contains("ask about budget"));
        assert_eq!(msgs.len(), 1 + HISTORY_TURNS + 1);
        assert_eq!(msgs[1].content, "m8", "oldest turns dropped");
        assert_eq!(msgs.last().unwrap().content, "What did I miss?");
        assert_eq!(spans, vec![(1_000, 3_000)]);
    }

    #[test]
    fn citations_resolve_to_real_lines_only() {
        let spans = [(0, 1), (10, 11), (20, 21), (30, 31)];
        let got = cited(
            "a [T1] b [T2, T4] c [T2-T3] d [T3–4] e [T9] f [link]",
            &spans,
        );
        assert_eq!(got.keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(got[&4], (30, 31));
        assert!(cited("[T0] [T5]", &spans).is_empty());
    }
}
