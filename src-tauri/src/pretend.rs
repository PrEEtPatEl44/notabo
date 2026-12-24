//! Sits in on a pretend call (`pretend/`) with the code the app itself uses:
//! detection, the call's sound, who's talking, the consent message and
//! auto-stop. Run it with `scripts/pretend-call.sh meet|zoom`.
//!
//! Not covered: the pop-ups' buttons, transcription and AI notes.

use std::collections::HashSet;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notabo_ax::meet::Markers;
use notabo_core::MeetingId;
use notabo_detect::{Browser, Source};

use crate::autostop::{Action, AutoStop, Recording};
use crate::brain::{Brain, Input};
use crate::settings::Settings;
use crate::talking::{self, Talking};

const MESSAGE: &str = "Hi all, this is a test message from Notabo.";
/// Louder than this is someone talking; the gaps between lines are quieter.
const HEARD_DBFS: f32 = -50.0;

static APP: AtomicI32 = AtomicI32::new(0);

/// The pretend call's process, while there is one.
pub fn app() -> Option<i32> {
    Some(APP.load(Ordering::Relaxed)).filter(|p| *p != 0)
}

#[derive(serde::Deserialize, Clone, Debug)]
struct Event {
    /// Milliseconds since 1970.
    at: u64,
    event: String,
    #[serde(default)]
    who: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

struct Call {
    child: Child,
    dir: String,
}

impl Call {
    fn events(&self) -> Vec<Event> {
        std::fs::read_to_string(format!("{}/events.jsonl", self.dir))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    fn at(&self, event: &str) -> Option<u64> {
        self.events()
            .iter()
            .find(|e| e.event == event)
            .map(|e| e.at)
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // The browser closes itself when its launcher is told to stop.
        let _ = Command::new("/bin/kill")
            .arg(self.child.id().to_string())
            .status();
        let _ = self.child.wait();
        APP.store(0, Ordering::Relaxed);
    }
}

/// Every check runs, so one failure doesn't hide the next.
#[derive(Default)]
struct Report(u32);

impl Report {
    fn check(&mut self, what: &str, ok: bool, seen: impl std::fmt::Debug) {
        println!("{} {what} ({seen:?})", if ok { "PASS" } else { "FAIL" });
        self.0 += u32::from(!ok);
    }
}

#[test]
#[ignore = "opens a window and plays sound; run scripts/pretend-call.sh"]
fn sits_in_on_a_pretend_call() {
    let var = |name| std::env::var(name).expect("run scripts/pretend-call.sh");
    let (kind, dir, launch) = (
        var("NOTABO_PRETEND_KIND"),
        var("NOTABO_PRETEND_DIR"),
        var("NOTABO_PRETEND_LAUNCH"),
    );
    let source = match kind.as_str() {
        "meet" => Source::Browser(Browser::Chrome),
        _ => Source::Zoom,
    };
    let own = std::process::id() as i32;
    assert!(
        notabo_detect::sources(&notabo_detect::mic_users().unwrap(), own).is_empty(),
        "a call is already on; try again after it"
    );
    let other_chrome = Command::new("/usr/bin/pgrep")
        .args(["-x", "Google Chrome"])
        .output()
        .is_ok_and(|o| o.status.success());

    // The call's sound, as the app records it.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut sound = rt
        .block_on(async { notabo_audio::system::start() })
        .expect("system audio");
    let talking = Arc::new(Talking::default());
    // What was heard, and when the first of it was.
    let heard = Arc::new(Mutex::new((0, Vec::<i16>::new())));
    rt.spawn({
        let (talking, heard) = (talking.clone(), heard.clone());
        async move {
            while let Some(chunk) = sound.chunks.recv().await {
                talking.sent(chunk.len());
                let mut heard = heard.lock().unwrap();
                if heard.1.is_empty() {
                    heard.0 = now_ms() - chunk.len() as u64 * 1_000 / 16_000;
                }
                heard.1.extend_from_slice(&chunk);
            }
        }
    });

    let _ = std::fs::remove_file(format!("{dir}/events.jsonl"));
    let child = Command::new("/bin/sh")
        .args(["-c", &launch])
        .spawn()
        .unwrap();
    let call = Call { child, dir };
    let begun = Instant::now();
    let pid = loop {
        let open = call.events().into_iter().find(|e| e.event == "open");
        match source {
            Source::Zoom => break call.child.id() as i32,
            _ if open.is_some() => break open.unwrap().who.parse().unwrap(),
            _ => assert!(begun.elapsed().as_secs() < 30, "the call didn't open"),
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    APP.store(pid, Ordering::Relaxed);
    if kind == "meet" {
        talking::watch(&talking, Markers::default());
    }

    let mut settings = Settings::default();
    settings.consent.post_in_chat = true;
    let note = MeetingId::now_v7();
    let mut brain = Brain::default();
    let mut autostop = AutoStop::new(
        Duration::from_secs(3),
        Duration::from_secs(900),
        Duration::from_secs(2),
    );
    let (mut offered, mut ended, mut stopped) = (None, None, None);
    let mut posting = None;
    let mut label = None;
    while stopped.is_none() && begun.elapsed().as_secs() < 90 {
        std::thread::sleep(Duration::from_secs(1));
        let present: HashSet<Source> =
            notabo_detect::sources(&notabo_detect::mic_users().unwrap(), own);
        let out = brain.step(
            Some(&mut autostop),
            Input {
                now: Instant::now(),
                present: &present,
                settings: &settings,
                recording: Some(offered.map(|_| Recording {
                    meeting_id: note,
                    paused: false,
                    quiet_for: Duration::ZERO,
                    others_quiet_for: Some(quiet_for(&heard.lock().unwrap().1)),
                })),
                slept: false,
            },
        );
        if out.offer.contains(&source) {
            // As if the user clicked Take notes at once.
            offered = Some(now_ms());
            if kind == "meet" && !other_chrome {
                // In the background, like the app: a browser can take its time.
                label = Some(std::thread::spawn(move || {
                    let asked = Instant::now();
                    let label = crate::brain::label(source, notabo_detect::meet::has_meet_call);
                    println!("     asking Chrome took {:?}", asked.elapsed());
                    label
                }));
            }
        }
        if out.ended.contains(&source) {
            ended = Some(now_ms());
        }
        if !out.consent.is_empty() {
            posting = Some(std::thread::spawn(move || match source {
                Source::Zoom => crate::consent::post_in_zoom(Some(pid), MESSAGE).map(|()| true),
                Source::Browser(b) => crate::consent::post_in_meet(
                    b,
                    MESSAGE,
                    || app().is_some(),
                    |f| println!("     chat: {f}"),
                ),
            }));
        }
        if out.actions.iter().any(|a| matches!(a, Action::Stop(_))) {
            stopped = Some(now_ms());
        }
    }

    let events = call.events();
    let (lobby, joined, over) = (call.at("lobby"), call.at("joined"), call.at("ended"));
    drop(call);
    let mut r = Report::default();
    r.check(
        "the call ran without errors",
        over.is_some() && !events.iter().any(|e| e.event == "error"),
        over,
    );
    let since = |from: Option<u64>, to: Option<u64>| Some((to? as i64 - from? as i64) as f64 / 1e3);
    let took = since(lobby, offered);
    r.check(
        "the call was noticed within 8 s",
        took.is_some_and(|s| s < 8.0),
        took,
    );
    let label = label.and_then(|l| l.is_finished().then(|| l.join().unwrap()).flatten());
    if kind == "meet" {
        if other_chrome {
            println!("SKIP recognised by its Meet address (another Chrome is open)");
        } else {
            r.check(
                "recognised as Google Meet",
                label.as_deref() == Some("Google Meet"),
                &label,
            );
        }
    }

    // The message, once.
    let posted = posting.map(|p| p.join().unwrap());
    r.check(
        "the consent message was posted",
        matches!(posted, Some(Ok(true))),
        &posted,
    );
    let chat: Vec<_> = events.iter().filter(|e| e.event == "chat").collect();
    r.check(
        "everyone got it once, after joining",
        chat.len() == 1 && chat[0].who == MESSAGE && Some(chat[0].at) >= joined,
        chat.len(),
    );

    // The sound and the names, line by line.
    let (sound_from, pcm) = {
        let h = heard.lock().unwrap();
        (h.0, h.1.clone())
    };
    let lines = lines(&events);
    let silent = pcm.iter().all(|s| *s == 0);
    if silent {
        println!("SKIP the sound: macOS gave only silence (no System Audio Recording permission?)");
    }
    for (who, from, to) in &lines {
        let (a, b) = (
            from.saturating_sub(sound_from),
            to.saturating_sub(sound_from),
        );
        if !silent {
            let part = |ms: u64| (ms as usize * 16).min(pcm.len());
            let db = notabo_audio::level_dbfs(&pcm[part(a)..part(b)]);
            r.check(&format!("heard {who}"), db > HEARD_DBFS, db);
        }
        if kind == "meet" {
            let shared = lines.iter().any(|(w, f, t)| w != who && f < to && t > from);
            let name = talking.who(None, a, b);
            // Two at once: no name is fine, someone else's isn't.
            let ok = name.as_deref() == Some(who) || (shared && name.is_none());
            r.check(&format!("named {who}"), ok, &name);
        }
    }
    r.check("everyone spoke", lines.len() == 6, lines.len());

    let took = since(over, ended);
    r.check(
        "the end was noticed in 9 to 14 s",
        took.is_some_and(|s| (9.0..14.0).contains(&s)),
        took,
    );
    let took = since(ended, stopped);
    r.check(
        "the note stopped itself after",
        took.is_some_and(|s| s < 8.0),
        took,
    );
    let _ = notabo_audio::file::write(format!("{}/heard.wav", var("NOTABO_PRETEND_DIR")), &pcm);
    assert_eq!(r.0, 0, "{} checks failed", r.0);
}

/// How long the call has been quiet.
fn quiet_for(pcm: &[i16]) -> Duration {
    let quiet = pcm
        .rchunks(1_600)
        .take_while(|c| notabo_audio::level_dbfs(c) < HEARD_DBFS)
        .count();
    Duration::from_millis(quiet as u64 * 100)
}

/// Who said something, from when to when.
fn lines(events: &[Event]) -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = Vec::new();
    for e in events {
        match e.event.as_str() {
            "talks" => out.push((e.who.clone(), e.at, 0)),
            "stops" => {
                if let Some(l) = out.iter_mut().find(|l| l.0 == e.who && l.2 == 0) {
                    l.2 = e.at;
                }
            }
            _ => {}
        }
    }
    out.retain(|l| l.2 > 0);
    out
}
