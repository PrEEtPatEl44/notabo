//! Speaker echo: on laptop speakers, the mic also hears the other people, so
//! their words come back a second time in "Me" lines. Headphones don't have
//! this problem. Rather than cancel the echo in the audio, take the words
//! "Them" said at about the same time out of "Me" lines.

use std::collections::HashMap;
use std::ops::Range;

use crate::{Channel, TranscriptSegment};

/// How far apart (ms) an echo and its source may start. Covers speaker and
/// room delay plus differences in how the two streams were segmented.
pub const ECHO_WINDOW_MS: u64 = 3_000;
/// Share of a line's words that must appear in nearby system segments for all
/// of it to be an echo.
pub const ECHO_OVERLAP: f32 = 0.7;
/// Below this many words, only an exact repeat counts as an echo, so a short
/// "yeah" of the user's own isn't dropped because someone else said it too.
const MIN_WORDS: usize = 3;
/// Only this many of their words in a row are cut out of a line: people often
/// share shorter ones ("I would like to").
const MIN_RUN: usize = 5;

/// A line's words for comparing, and where each is in the text.
fn words(text: &str) -> Vec<(String, Range<usize>)> {
    let mut out = Vec::new();
    let mut from = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), from) {
            (false, None) => from = Some(i),
            (true, Some(start)) => {
                let word: String = text[start..i]
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect();
                if !word.is_empty() {
                    out.push((word, start..i));
                }
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// Whether the mic hears the call. Two long echoes show that; one could be the
/// user repeating someone.
pub fn on_speakers<'a>(
    lines: impl IntoIterator<Item = &'a TranscriptSegment>,
    system: &[TranscriptSegment],
) -> bool {
    lines
        .into_iter()
        .filter(|mic| {
            let theirs = near(mic, system);
            let theirs: Vec<&str> = theirs.iter().flatten().map(String::as_str).collect();
            let mine = words(&mic.text);
            let mine: Vec<&str> = mine.iter().map(|(w, _)| w.as_str()).collect();
            mic.channel == Channel::Mic && !echoes(&mine, &theirs).is_empty()
        })
        .nth(1)
        .is_some()
}

/// What was said in the call around a mic line, word by word.
fn near(mic: &TranscriptSegment, system: &[TranscriptSegment]) -> Vec<Vec<String>> {
    let mut near: Vec<&TranscriptSegment> = system
        .iter()
        .filter(|s| s.channel == Channel::System)
        // Overlapping once each is widened by the window.
        .filter(|s| {
            s.start_ms <= mic.end_ms + ECHO_WINDOW_MS && mic.start_ms <= s.end_ms + ECHO_WINDOW_MS
        })
        .collect();
    near.sort_by_key(|s| s.start_ms);
    near.iter()
        .map(|s| words(&s.text).into_iter().map(|(w, _)| w).collect())
        .collect()
}

/// The user's own words in a mic line: its text without what was said in the
/// `system` segments around it. Empty if all of it was an echo.
///
/// Both sides say "yeah" and "I think so" all the time, so short or partial
/// matches only count when the call plays on `speakers` (see [`on_speakers`]).
pub fn own_words(mic: &TranscriptSegment, system: &[TranscriptSegment], speakers: bool) -> String {
    let whole = || mic.text.clone();
    if mic.channel != Channel::Mic {
        return whole();
    }
    let theirs = near(mic, system);
    let spans = words(&mic.text);
    let mine: Vec<&str> = spans.iter().map(|(w, _)| w.as_str()).collect();
    if mine.is_empty() || theirs.is_empty() {
        return whole();
    }
    if mine.len() < MIN_WORDS {
        return if speakers && theirs.iter().any(|t| *t == mine) {
            String::new()
        } else {
            whole()
        };
    }
    let theirs: Vec<&str> = theirs.iter().flatten().map(String::as_str).collect();
    let echoes = echoes(&mine, &theirs);
    if echoes.is_empty() {
        return if speakers && mostly(&mine, &theirs) {
            String::new()
        } else {
            whole()
        };
    }

    // What's left between and around the echoes.
    let mut left = Vec::new();
    let mut from = 0;
    for e in &echoes {
        left.push((from..e.mine.start, Some(e.theirs.start)));
        from = e.mine.end;
    }
    left.push((from..mine.len(), None));
    let last = left.len() - 1;
    let end = echoes[echoes.len() - 1].theirs.end;
    let pieces: Vec<&str> = left
        .into_iter()
        .enumerate()
        .filter(|(i, (r, before))| {
            let piece = &mine[r.clone()];
            match piece.len() {
                0 => false,
                // A word or two next to an echo is the user's own, unless it
                // sounds like what they said there: then it was misheard.
                n if n < MIN_WORDS => {
                    let heard = match before {
                        _ if *i == last => theirs.get(end..end + n),
                        Some(b) if *i == 0 => b.checked_sub(n).and_then(|a| theirs.get(a..*b)),
                        _ => return false,
                    };
                    !heard.is_some_and(|h| h.iter().zip(piece).all(|(a, b)| alike(a, b)))
                }
                _ => !mostly(piece, &theirs),
            }
        })
        .map(|(_, (r, _))| {
            mic.text[spans[r.start].1.start..spans[r.end - 1].1.end]
                .trim_start_matches(|c: char| !c.is_alphanumeric())
        })
        .collect();
    if !speakers && !pieces.is_empty() {
        return whole();
    }
    let text = pieces.join(" ");
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => text,
    }
}

/// Whether nearly all of these words are among theirs, in any order.
fn mostly(mine: &[&str], theirs: &[&str]) -> bool {
    let mut left: HashMap<&str, usize> = HashMap::new();
    for w in theirs {
        *left.entry(w).or_default() += 1;
    }
    let matched = mine
        .iter()
        .filter(|w| match left.get_mut(*w) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        })
        .count();
    matched as f32 / mine.len() as f32 >= ECHO_OVERLAP
}

/// The same words in both lines.
struct Echo {
    mine: Range<usize>,
    theirs: Range<usize>,
    matched: usize,
}

/// Stretches of my words that repeat theirs, in order. A word or two heard
/// differently in between doesn't end one.
fn echoes(mine: &[&str], theirs: &[&str]) -> Vec<Echo> {
    let mut blocks = Vec::new();
    common(mine, theirs, 0, 0, &mut blocks);
    let mut out: Vec<Echo> = Vec::new();
    for b in blocks {
        if let Some(e) = out.last_mut() {
            // A single shared word has to be right next to the rest.
            let near = if b.matched.min(e.matched) > 1 { 2 } else { 1 };
            if b.mine.start - e.mine.end <= near && b.theirs.start - e.theirs.end <= near + 1 {
                e.mine.end = b.mine.end;
                e.theirs.end = b.theirs.end;
                e.matched += b.matched;
                continue;
            }
        }
        out.push(b);
    }
    out.retain(|e| e.matched >= MIN_RUN);
    out
}

/// The longest run of words both have, then the same before and after it.
fn common(mine: &[&str], theirs: &[&str], m0: usize, t0: usize, out: &mut Vec<Echo>) {
    let mut best = (0, 0, 0);
    // Length of the run ending at the previous word of mine and each of theirs.
    let mut runs = vec![0; theirs.len() + 1];
    for (i, m) in mine.iter().enumerate() {
        for j in (0..theirs.len()).rev() {
            runs[j + 1] = if *m == theirs[j] { runs[j] + 1 } else { 0 };
            if runs[j + 1] > best.0 {
                best = (runs[j + 1], i + 1 - runs[j + 1], j + 1 - runs[j + 1]);
            }
        }
    }
    let (n, m, t) = best;
    if n == 0 {
        return;
    }
    common(&mine[..m], &theirs[..t], m0, t0, out);
    out.push(Echo {
        mine: m0 + m..m0 + m + n,
        theirs: t0 + t..t0 + t + n,
        matched: n,
    });
    common(
        &mine[m + n..],
        &theirs[t + n..],
        m0 + m + n,
        t0 + t + n,
        out,
    );
}

/// Two words that could be the same one heard twice ("pump", "bump").
fn alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let changed = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = changed.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()] * 3 <= a.len().max(b.len())
}

/// Takes echoes out of the mic's segments, and those that were nothing else
/// out of the list, keeping everything else in order.
pub fn drop_echoes(segments: Vec<TranscriptSegment>) -> Vec<TranscriptSegment> {
    let system: Vec<TranscriptSegment> = segments
        .iter()
        .filter(|s| s.channel == Channel::System)
        .cloned()
        .collect();
    let speakers = on_speakers(&segments, &system);
    segments
        .into_iter()
        .filter_map(|mut s| {
            if s.channel == Channel::Mic {
                s.text = own_words(&s, &system, speakers);
            }
            (!s.text.trim().is_empty()).then_some(s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeetingId;

    fn is_echo(mic: &TranscriptSegment, system: &[TranscriptSegment]) -> bool {
        own_words(mic, system, true).is_empty()
    }

    /// My words in `mic`, said while they said `them`.
    fn mine(mic: &str, them: &str) -> String {
        own_words(
            &seg(Channel::Mic, 10_300, 16_000, mic),
            &[seg(Channel::System, 10_000, 15_000, them)],
            true,
        )
    }

    const THEM: &str =
        "We have four thousand dollars left. I'd spend half of it on the water pump.";

    #[test]
    fn only_the_echo_is_cut_out_of_a_line() {
        let cut = |mic| mine(mic, THEM);
        assert_eq!(
            cut("we have four thousand dollars left wait, is that after tax?"),
            "Wait, is that after tax?"
        );
        assert_eq!(
            cut("Hold on a second. I'd spend half of it on the water pump"),
            "Hold on a second."
        );
        assert_eq!(
            cut(
                "We have four thousand dollars left. Is that after tax? I'd spend half of it on the water pump."
            ),
            "Is that after tax?"
        );
    }

    #[test]
    fn a_short_reply_next_to_an_echo_stays_but_a_misheard_word_goes() {
        assert_eq!(
            mine("I'd spend half of it on the water pump. Okay.", THEM),
            "Okay."
        );
        assert_eq!(
            mine("Yes. We have four thousand dollars left.", THEM),
            "Yes."
        );
        assert_eq!(mine("I'd spend half of it on the water bump", THEM), "");
        assert_eq!(
            mine(
                "we have for thousand dollars left I'd spend half of it",
                THEM
            ),
            ""
        );
    }

    #[test]
    fn a_few_words_in_common_are_not_an_echo() {
        for own in [
            "I'd spend half on new chairs and keep the rest for the summer party",
            "How many dollars left? I thought we have five hundred",
        ] {
            assert_eq!(mine(own, THEM), own);
        }
    }

    #[test]
    fn works_in_any_alphabet() {
        assert_eq!(
            mine("मुझे लगता है कि यह ठीक है. रुको", "मुझे लगता है कि यह ठीक है"),
            "रुको"
        );
        assert_eq!(mine("…", THEM), "…");
    }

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
    fn without_speakers_only_long_repeats_go() {
        let call = [
            seg(Channel::System, 0, 1_000, "Yeah."),
            seg(Channel::System, 1_500, 4_000, "I think so, let's do it."),
        ];
        let me = [
            seg(Channel::Mic, 800, 1_200, "Yeah."),
            seg(Channel::Mic, 3_000, 4_500, "I think so."),
        ];
        let lines = || call.iter().chain(&me).cloned().collect::<Vec<_>>();
        assert_eq!(drop_echoes(lines()).len(), 4, "both can say that");
        let agreeing = seg(
            Channel::Mic,
            3_000,
            6_000,
            "I think so, let's do it on Monday.",
        );
        assert_eq!(own_words(&agreeing, &call, false), agreeing.text);

        // Two long echoes: the mic hears the call, so those were echoes too.
        let mut lines = lines();
        for (at, text) in [
            (20_000, "Can everyone see my screen now?"),
            (30_000, "Then let's look at the budget."),
        ] {
            lines.push(seg(Channel::System, at, at + 2_000, text));
            lines.push(seg(Channel::Mic, at + 200, at + 2_200, text));
        }
        let left = drop_echoes(lines);
        assert!(
            left.iter().all(|s| s.channel == Channel::System),
            "{left:?}"
        );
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
