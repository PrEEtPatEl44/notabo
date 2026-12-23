//! Who's talking, as Google Meet shows it: puts names on the other people's
//! lines. The call's page is read through Accessibility (`notabo-ax`) a few
//! times a second. When Meet doesn't show who it is (its tab isn't in front,
//! or its page changed), a line keeps the voice number it came with, which
//! gets the name too once it's clear whose voice that is.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "macos")]
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use notabo_ax::meet::Markers;

/// Meet marks a tile a moment after the person starts talking.
const LAG_MS: i64 = 300;
/// How much after a line still counts, so short ones aren't missed.
const TAIL_MS: i64 = 300;
/// How long one look stays true if the next one is late.
const STALE_MS: u64 = 1_000;
/// Changes kept; lines arrive seconds after they're said, so this is plenty.
const HISTORY: usize = 2_000;
/// A voice is known once this much of it was heard with a name, nearly always
/// the same one. Then all its lines get that name.
const KNOWN_VOICE_MS: u64 = 5_000;

/// Times are in milliseconds of call audio sent to transcription, like the
/// lines' own times, so pausing doesn't shift them.
#[derive(Default)]
pub struct Talking {
    sent_samples: AtomicU64,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    /// Who was talking from each time on, until the next entry.
    changes: VecDeque<(u64, Vec<String>)>,
    /// When the last look was.
    looked: u64,
    /// Voice label → how long it was heard with each name.
    voices: HashMap<String, HashMap<String, u64>>,
}

impl Talking {
    /// Call audio went to transcription.
    pub fn sent(&self, samples: usize) {
        self.sent_samples
            .fetch_add(samples as u64, Ordering::Relaxed);
    }

    fn now(&self) -> u64 {
        self.sent_samples.load(Ordering::Relaxed) * 1_000 / u64::from(notabo_audio::SAMPLE_RATE)
    }

    /// These people are talking now (none: nobody else, or Meet can't be seen).
    pub fn look(&self, mut names: Vec<String>) {
        names.sort();
        names.dedup();
        let now = self.now();
        let mut seen = self.seen.lock().unwrap();
        // After a gap nobody knows who was talking.
        let gap = seen.looked + STALE_MS;
        if now > gap && seen.changes.back().is_some_and(|(_, n)| !n.is_empty()) {
            seen.changes.push_back((gap, Vec::new()));
        }
        seen.looked = now;
        if seen.changes.back().is_none_or(|(_, n)| *n != names) {
            seen.changes.push_back((now, names));
        }
        while seen.changes.len() > HISTORY {
            seen.changes.pop_front();
        }
    }

    /// Who Meet showed saying a line, if that's clear. `voice` is its label
    /// from the transcription provider.
    pub fn who(&self, voice: Option<&str>, start_ms: u64, end_ms: u64) -> Option<String> {
        let mut seen = self.seen.lock().unwrap();
        let name = seen.shown(start_ms, end_ms)?;
        if let Some(voice) = voice {
            let heard = seen.voices.entry(voice.into()).or_default();
            *heard.entry(name.clone()).or_default() += end_ms.saturating_sub(start_ms);
        }
        Some(name)
    }

    /// Whose voice this is, from what was heard so far.
    pub fn voice(&self, voice: &str) -> Option<String> {
        let seen = self.seen.lock().unwrap();
        let heard = seen.voices.get(voice)?;
        let total: u64 = heard.values().sum();
        let (name, ms) = heard.iter().max_by_key(|(_, ms)| **ms)?;
        (total >= KNOWN_VOICE_MS && ms * 5 >= total * 4).then(|| name.clone())
    }
}

impl Seen {
    /// Who Meet showed talking during a line. Nobody if it was mostly someone
    /// else's turn (the user's, say), or two people about as much.
    fn shown(&self, start_ms: u64, end_ms: u64) -> Option<String> {
        let (start, end) = (start_ms as i64, end_ms as i64 + TAIL_MS);
        let last = (self.looked + STALE_MS) as i64;
        let ends = self.changes.iter().skip(1).map(|(t, _)| *t as i64);
        let mut spoke: HashMap<&str, i64> = HashMap::new();
        for ((from, names), to) in self.changes.iter().zip(ends.chain([last])) {
            let overlap = (to - LAG_MS).min(end) - (*from as i64 - LAG_MS).max(start);
            if overlap > 0 {
                for n in names {
                    *spoke.entry(n).or_default() += overlap;
                }
            }
        }
        let total: i64 = spoke.values().sum();
        let (name, ms) = spoke.into_iter().max_by_key(|(_, ms)| *ms)?;
        (ms * 4 >= end - start && ms * 5 >= total * 3).then(|| name.to_string())
    }
}

/// Meet's markers from the server, if it has newer ones than this app.
pub async fn markers(server_url: &str, token: &str) -> Markers {
    let ask = async {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        http.get(format!(
            "{}/v1/meet/markers",
            server_url.trim_end_matches('/')
        ))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json::<Markers>()
        .await
    };
    // An older server doesn't have the route.
    ask.await
        .unwrap_or_else(|_: reqwest::Error| Markers::default())
}

/// Between looks at who's talking.
#[cfg(target_os = "macos")]
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Between full reads of the page: people join, leave and move around.
#[cfg(target_os = "macos")]
const READ_EVERY: Duration = Duration::from_secs(2);
/// Between searches for a call.
#[cfg(target_os = "macos")]
const SEARCH_EVERY: Duration = Duration::from_secs(5);

/// Watches the Meet call on its own thread for as long as `talking` is used
/// (until the recording stops). Does nothing until Notabo may use the browser.
#[cfg(target_os = "macos")]
pub fn watch(talking: &Arc<Talking>, markers: Markers) {
    use notabo_ax::{
        macos::{AxNode, WholePages},
        meet,
    };
    let talking = Arc::downgrade(talking);
    let work = move || {
        let mut me = None;
        let mut browser = None;
        let mut tiles = Vec::new();
        let mut read: Option<Instant> = None;
        while let Some(t) = talking.upgrade() {
            if browser.is_none() {
                browser = browsers_in_a_call().into_iter().find_map(|pid| {
                    let app = AxNode::app(pid, 1.5);
                    meet::in_front(&app).then(|| (WholePages::of(&app), app))
                });
            }
            let Some((whole, app)) = &mut browser else {
                drop(t);
                std::thread::sleep(SEARCH_EVERY);
                continue;
            };
            if read.is_none_or(|r| r.elapsed() >= READ_EVERY) {
                read = Some(Instant::now());
                whole.keep();
                tiles = meet::others(app, &markers, &mut me).unwrap_or_default();
                // The tab went behind another, or the call is over.
                if tiles.is_empty() && !meet::in_front(app) {
                    browser = None;
                }
            }
            let now: Vec<_> = tiles.iter().map(|p| (p, p.talking(&markers))).collect();
            if now.iter().any(|(_, talking)| talking.is_none()) {
                read = None;
            }
            t.look(
                now.into_iter()
                    .filter(|(_, talking)| *talking == Some(true))
                    .map(|(p, _)| p.name.clone())
                    .collect(),
            );
            drop(t);
            std::thread::sleep(LOOK_EVERY);
        }
    };
    let _ = std::thread::Builder::new()
        .name("notabo-talking".into())
        .spawn(work);
}

/// The browsers using the microphone that Notabo may use. Others are left alone: reading a
/// browser's pages makes it do extra work.
#[cfg(target_os = "macos")]
fn browsers_in_a_call() -> Vec<i32> {
    let users = notabo_detect::mic_users().unwrap_or_default();
    notabo_detect::sources(&users, std::process::id() as i32)
        .into_iter()
        .filter_map(|s| match s {
            // macOS is only asked about a browser with a Meet call in it.
            notabo_detect::Source::Browser(b)
                if notabo_ax::macos::trusted_for(s.bundle_id())
                    || (notabo_detect::meet::has_meet_call(b) == Some(true)
                        && crate::consent::may_use(s)) =>
            {
                crate::consent::browser_pid(b)
            }
            notabo_detect::Source::Browser(_) => None,
            notabo_detect::Source::Zoom => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `looks` (who's talking, for how many ms) a quarter second at a
    /// time, the way the watcher does.
    fn call(looks: &[(&[&str], u64)]) -> Talking {
        let t = Talking::default();
        for (names, ms) in looks {
            for _ in 0..ms / 250 {
                t.look(names.iter().map(|n| n.to_string()).collect());
                t.sent(4_000);
            }
        }
        t
    }

    #[test]
    fn a_line_belongs_to_whoever_was_talking() {
        let t = call(&[(&["Ada"], 4_000), (&["Dana"], 4_000), (&[], 4_000)]);
        let who = |a, b| t.who(None, a, b);
        assert_eq!(who(500, 3_000).as_deref(), Some("Ada"));
        // Meet is a little late: Dana had already started.
        assert_eq!(who(3_750, 6_000).as_deref(), Some("Dana"));
        assert_eq!(who(2_000, 4_500).as_deref(), Some("Ada"), "mostly Ada");
        assert_eq!(who(2_500, 5_000), None, "about as much each");
        assert_eq!(who(9_000, 11_000), None, "nobody else was talking");
        assert_eq!(who(7_500, 10_500), None, "hardly any of it was Dana");
    }

    #[test]
    fn talking_at_the_same_time_is_not_guessed() {
        let t = call(&[(&["Ada", "Dana"], 3_000)]);
        assert_eq!(t.who(None, 500, 2_000), None);
    }

    #[test]
    fn a_voice_is_known_once_enough_was_heard_with_one_name() {
        let t = call(&[(&["Ada"], 8_000), (&["Dana"], 2_000), (&[], 10_000)]);
        t.who(Some("speaker_0"), 0, 3_000);
        assert_eq!(t.voice("speaker_0"), None, "too little to be sure");
        t.who(Some("speaker_0"), 3_000, 7_000);
        assert_eq!(t.voice("speaker_0").as_deref(), Some("Ada"));
        assert_eq!(t.voice("speaker_1"), None, "a voice Meet never named");
        assert_eq!(t.who(Some("speaker_0"), 15_000, 17_000), None, "not shown");
        // Two people the provider took for one voice: no more guessing.
        t.who(Some("speaker_0"), 8_000, 10_000);
        assert_eq!(t.voice("speaker_0"), None);
    }

    #[test]
    fn nothing_is_assumed_while_nobody_was_looking() {
        let t = call(&[(&["Ada"], 2_000)]);
        t.sent(16_000 * 10); // 10 s without a look
        assert_eq!(t.who(None, 8_000, 10_000), None);
        t.look(vec!["Ada".into()]);
        assert_eq!(t.who(None, 5_000, 9_000), None, "nor afterwards");
        assert_eq!(t.who(None, 12_000, 12_500).as_deref(), Some("Ada"));
    }

    #[tokio::test]
    async fn markers_come_from_the_server_when_it_has_them() {
        use axum::{Router, routing::get};
        let serve = |body: Option<&'static str>| async move {
            let app = match body {
                Some(b) => Router::new().route("/v1/meet/markers", get(move || async move { b })),
                None => Router::new(),
            };
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/", l.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
            markers(&url, "t").await
        };
        let new = serve(Some(r#"{"talking":"new"}"#)).await;
        assert_eq!(new.talking, "new");
        assert_eq!(new.tile, Markers::default().tile);
        assert_eq!(serve(Some("{}")).await, Markers::default());
        assert_eq!(serve(None).await, Markers::default(), "an older server");
    }
}
