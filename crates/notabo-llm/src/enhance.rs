//! Enhanced notes: the user's rough notes plus the transcript become clean
//! meeting notes.
//!
//! The model sees the transcript as numbered lines (`T12 Them: …`) and the
//! raw notes as `N3 …`, and tags each output line with the lines it came from
//! (`[T12,T14]`, `[N3]`). [`parse`] keeps only tags that point at real lines
//! and turns them into [`SourceRef`]s. Whether a line is the user's own
//! (black) or AI-written (grey) is decided here, not by the model: a line is
//! the user's if it cites a raw-note line that says the same thing.

use std::collections::HashSet;

use notabo_core::event::BRIEF_INTRO;
use notabo_core::{NoteBlock, SourceRef, Template, TranscriptSegment, echo};

use crate::Message;

/// Used until templates (PRE-63) let the user pick one.
pub const DEFAULT_TEMPLATE: &str = "Start with a one-line summary. Then sections with \
`### ` headings for the main topics, as short bullet points. End with `### Action items` \
(who, what, when) if there are any.";

pub struct Input<'a> {
    pub title: &'a str,
    /// What the calendar says about it (`Event::brief`).
    pub calendar: Option<&'a str>,
    pub raw_notes: &'a str,
    pub transcript: &'a [TranscriptSegment],
    pub template: Option<&'a Template>,
}

/// What the numbered lines in the prompt refer to.
pub struct Index {
    transcript: Vec<(u64, u64)>,
    raw_notes: Vec<String>,
}

pub fn prompt(input: &Input) -> (Vec<Message>, Index) {
    let raw_notes: Vec<String> = input
        .raw_notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();

    let mut body = format!("Meeting title: {}\n\n", input.title);
    if let Some(calendar) = input.calendar {
        body.push_str(&format!("## Calendar\n{calendar}\n"));
    }
    body.push_str("## My notes\n");
    if raw_notes.is_empty() {
        body.push_str("(none)\n");
    }
    for (i, l) in raw_notes.iter().enumerate() {
        body.push_str(&format!("N{} {}\n", i + 1, l));
    }
    body.push_str("\n## Transcript\n");
    let (lines, spans) = number_transcript(input.transcript);
    body.push_str(&lines);

    let template = input
        .template
        .map(|t| t.instructions.as_str())
        .unwrap_or(DEFAULT_TEMPLATE);
    let about_calendar = match input.calendar {
        Some(_) => format!("\n\n{BRIEF_INTRO}"),
        None => String::new(),
    };
    let system = format!(
        "You write meeting notes for the user (\"Me\"). Combine their own notes with the \
transcript into clean, accurate notes. Keep every point from \"My notes\", in the user's own \
words where possible, and add what's missing from the transcript. Never invent facts.\n\n\
Format: Markdown, one point per line. After each line that states something, add the lines \
it comes from in square brackets, e.g. `- Budget approved for Q3 [T12,T14]` or `- Follow up \
with legal [N3]`. Cite only line ids that exist. Headings get no tags.{about_calendar}\n\n\
Structure: {template}"
    );
    let index = Index {
        transcript: spans,
        raw_notes,
    };
    (vec![Message::system(system), Message::user(body)], index)
}

/// The transcript as numbered `T#` lines (speaker echo dropped), and the
/// time span of each line. Chat uses the same numbering, so `[T#]` means the
/// same thing everywhere.
pub fn number_transcript(transcript: &[TranscriptSegment]) -> (String, Vec<(u64, u64)>) {
    let transcript = echo::drop_echoes(transcript.to_vec());
    if transcript.is_empty() {
        return ("(none)\n".into(), Vec::new());
    }
    let mut out = String::new();
    for (i, s) in transcript.iter().enumerate() {
        out.push_str(&format!("T{} {}: {}\n", i + 1, s.who(), s.text.trim()));
    }
    (
        out,
        transcript.iter().map(|s| (s.start_ms, s.end_ms)).collect(),
    )
}

/// Parses the model's full answer into note blocks with checked sources.
pub fn parse(text: &str, index: &Index) -> Vec<NoteBlock> {
    text.lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let (text, tags) = split_tags(line);
            let mut sources = Vec::new();
            let mut mine = false;
            let mut seen = HashSet::new();
            for tag in tags {
                if !seen.insert(tag.clone()) {
                    continue;
                }
                if let Some(n) = tag.strip_prefix('T').and_then(|n| n.parse::<usize>().ok())
                    && let Some(&(start_ms, end_ms)) =
                        n.checked_sub(1).and_then(|i| index.transcript.get(i))
                {
                    sources.push(SourceRef::Transcript { start_ms, end_ms });
                } else if let Some(n) = tag.strip_prefix('N').and_then(|n| n.parse::<usize>().ok())
                    && let Some(note) = n.checked_sub(1).and_then(|i| index.raw_notes.get(i))
                {
                    sources.push(SourceRef::RawNote { line: n - 1 });
                    mine |= same_point(&text, note);
                }
            }
            NoteBlock {
                text,
                ai_generated: !mine,
                sources,
            }
        })
        .collect()
}

/// Removes trailing `[T1,N2]`-style tags (and any left mid-line) from a line.
pub fn split_tags(line: &str) -> (String, Vec<String>) {
    let mut text = String::with_capacity(line.len());
    let mut tags = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']').map(|c| open + c) else {
            break;
        };
        let inner = &rest[open + 1..close];
        let ids: Vec<String> = inner
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let is_tag = !ids.is_empty()
            && ids.iter().all(|t| {
                (t.starts_with('T') || t.starts_with('N'))
                    && t.len() > 1
                    && t[1..].chars().all(|c| c.is_ascii_digit())
            });
        if is_tag {
            text.push_str(&rest[..open]);
            tags.extend(ids);
        } else {
            text.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    text.push_str(rest);
    // Collapse the space a removed tag leaves behind.
    let text = text
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let indent = line.len() - line.trim_start().len();
    (format!("{}{}", &line[..indent], text), tags)
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether an output line mostly repeats the user's raw note (so it stays black).
fn same_point(line: &str, note: &str) -> bool {
    let note = words(note);
    if note.is_empty() {
        return false;
    }
    let line: HashSet<String> = words(line).into_iter().collect();
    let kept = note.iter().filter(|w| line.contains(*w)).count();
    kept as f32 / note.len() as f32 >= 0.6 && line.len() <= note.len() * 2 + 3
}

#[cfg(test)]
mod tests {
    use super::*;
    use notabo_core::{Channel, MeetingId};

    fn seg(channel: Channel, start_ms: u64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            meeting_id: MeetingId::nil(),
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
    fn prompt_numbers_lines_and_drops_echoes() {
        let t = vec![
            seg(Channel::System, 0, "we will ship pricing on monday"),
            seg(Channel::Mic, 500, "we will ship pricing on monday"),
            seg(Channel::Mic, 5_000, "sounds good"),
            TranscriptSegment {
                name: Some("Dana Scully".into()),
                ..seg(Channel::System, 9_000, "me too")
            },
        ];
        let (msgs, index) = prompt(&Input {
            title: "Sync",
            calendar: Some("> Invited: Dana Scully\n"),
            raw_notes: "pricing monday\n\n follow up legal ",
            transcript: &t,
            template: None,
        });
        let body = &msgs[1].content;
        assert!(
            body.contains("N1 pricing monday\nN2 follow up legal\n"),
            "{body}"
        );
        assert!(
            body.contains("T1 Them: we will ship pricing on monday\nT2 Me: sounds good\nT3 Dana Scully: me too\n"),
            "{body}"
        );
        assert_eq!(
            index.transcript,
            vec![(0, 2_000), (5_000, 7_000), (9_000, 11_000)]
        );
        assert!(
            body.contains("## Calendar\n> Invited: Dana Scully\n\n## My notes\n"),
            "{body}"
        );
        assert!(msgs[0].content.contains(BRIEF_INTRO));
        assert!(msgs[0].content.contains(DEFAULT_TEMPLATE));
    }

    #[test]
    fn parse_checks_citations_and_marks_my_lines() {
        let index = Index {
            transcript: vec![(0, 2_000), (5_000, 7_000)],
            raw_notes: vec!["follow up with legal".into()],
        };
        let out = "### Pricing\n- Ships Monday [T1, T9]\n\n- Follow up with legal [N1]\n- Legal owns the contract review [N1,T2]\n- Kept [brackets] intact";
        let blocks = parse(out, &index);
        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[0].text, "### Pricing");
        assert!(blocks[0].sources.is_empty() && blocks[0].ai_generated);
        assert_eq!(blocks[1].text, "- Ships Monday");
        assert!(
            matches!(
                &blocks[1].sources[..],
                [SourceRef::Transcript {
                    start_ms: 0,
                    end_ms: 2_000
                }]
            ),
            "T9 doesn't exist"
        );
        assert!(!blocks[2].ai_generated, "repeats my note");
        assert!(
            blocks[3].ai_generated,
            "cites my note but says something new"
        );
        assert_eq!(blocks[3].sources.len(), 2);
        assert_eq!(blocks[4].text, "- Kept [brackets] intact");
    }

    #[test]
    fn split_tags_keeps_indentation() {
        assert_eq!(
            split_tags("  - a [T1] b [N2]"),
            ("  - a b".into(), vec!["T1".into(), "N2".into()])
        );
    }
}
