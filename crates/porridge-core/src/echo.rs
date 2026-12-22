//! Speaker echo: on laptop speakers, the mic also hears the other people, so
//! their words come back a second time as "Me" lines. Headphones don't have
//! this problem. Rather than cancel the echo in the audio, drop "Me" segments
//! that repeat what "Them" said at about the same time.

use std::collections::HashMap;

use crate::{Channel, TranscriptSegment};

/// How far apart (ms) an echo and its source may start. Covers speaker and
/// room delay plus differences in how the two streams were segmented.
pub const ECHO_WINDOW_MS: u64 = 3_000;
/// Share of a mic segment's words that must appear in nearby system segments.
pub const ECHO_OVERLAP: f32 = 0.7;
/// Below this many words, only an exact repeat counts as an echo, so a short
/// "yeah" of the user's own isn't dropped because someone else said it too.
const MIN_WORDS: usize = 3;

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether `mic` repeats what was said in the `system` segments around it.
pub fn is_echo(mic: &TranscriptSegment, system: &[TranscriptSegment]) -> bool {
    if mic.channel != Channel::Mic {
        return false;
    }
    let mine = words(&mic.text);
    if mine.is_empty() {
        return false;
    }
    let near: Vec<&TranscriptSegment> = system
        .iter()
        .filter(|s| s.channel == Channel::System)
        // Overlapping once each is widened by the window.
        .filter(|s| {
            s.start_ms <= mic.end_ms + ECHO_WINDOW_MS && mic.start_ms <= s.end_ms + ECHO_WINDOW_MS
        })
        .collect();
    if near.is_empty() {
        return false;
    }
    if mine.len() < MIN_WORDS {
        return near.iter().any(|s| words(&s.text) == mine);
    }
    let mut theirs: HashMap<String, usize> = HashMap::new();
    for s in &near {
        for w in words(&s.text) {
            *theirs.entry(w).or_default() += 1;
        }
    }
    let matched = mine
        .iter()
        .filter(|w| match theirs.get_mut(*w) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        })
        .count();
    matched as f32 / mine.len() as f32 >= ECHO_OVERLAP
}

/// Removes echoed mic segments, keeping everything else in order.
pub fn drop_echoes(segments: Vec<TranscriptSegment>) -> Vec<TranscriptSegment> {
    let system: Vec<TranscriptSegment> = segments
        .iter()
        .filter(|s| s.channel == Channel::System)
        .cloned()
        .collect();
    segments
        .into_iter()
        .filter(|s| !is_echo(s, &system))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeetingId;

    fn seg(channel: Channel, start_ms: u64, end_ms: u64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            meeting_id: MeetingId::nil(),
            channel,
            speaker: None,
            person_id: None,
            name: None,
            start_ms,
            end_ms,
            text: text.into(),
            is_final: true,
        }
    }

    #[test]
    fn drops_a_delayed_repeat_of_their_words() {
        let them = seg(
            Channel::System,
            10_000,
            14_000,
            "Can everyone see my screen? I'll start with the Q3 numbers.",
        );
        // The mic hears it slightly late and the STT hears it slightly wrong.
        let echo = seg(
            Channel::Mic,
            10_300,
            14_200,
            "can everyone see my screen I'll start with Q3 numbers",
        );
        assert!(is_echo(&echo, std::slice::from_ref(&them)));
    }

    #[test]
    fn keeps_my_own_words_while_they_talk() {
        let them = seg(
            Channel::System,
            10_000,
            14_000,
            "Can everyone see my screen? I'll start with the Q3 numbers.",
        );
        let mine = seg(
            Channel::Mic,
            11_000,
            12_500,
            "Yes, I can see it, go ahead please",
        );
        assert!(!is_echo(&mine, &[them]));
    }

    #[test]
    fn keeps_a_repeat_long_after_it_was_said() {
        let them = seg(
            Channel::System,
            10_000,
            12_000,
            "let's ship it on Friday then",
        );
        let me = seg(Channel::Mic, 40_000, 42_000, "let's ship it on Friday then");
        assert!(!is_echo(&me, &[them]));
    }

    #[test]
    fn short_replies_need_an_exact_repeat() {
        let them = seg(Channel::System, 5_000, 6_000, "Yeah, okay.");
        assert!(is_echo(
            &seg(Channel::Mic, 5_200, 6_100, "yeah okay"),
            std::slice::from_ref(&them)
        ));
        assert!(!is_echo(&seg(Channel::Mic, 5_200, 6_100, "okay"), &[them]));
    }

    #[test]
    fn echo_split_across_their_segments_is_still_found() {
        let a = seg(Channel::System, 1_000, 3_000, "The budget is approved.");
        let b = seg(
            Channel::System,
            3_100,
            5_000,
            "We hire two engineers in January.",
        );
        let echo = seg(
            Channel::Mic,
            1_400,
            5_300,
            "the budget is approved we hire two engineers in January",
        );
        assert!(is_echo(&echo, &[a, b]));
    }

    #[test]
    fn drop_echoes_keeps_order_and_their_lines() {
        let out = drop_echoes(vec![
            seg(Channel::System, 0, 2_000, "Hi, thanks for joining today."),
            seg(Channel::Mic, 300, 2_200, "hi thanks for joining today"),
            seg(Channel::Mic, 2_500, 4_000, "Happy to be here, thanks."),
        ]);
        let texts: Vec<&str> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Hi, thanks for joining today.", "Happy to be here, thanks."]
        );
    }
}
