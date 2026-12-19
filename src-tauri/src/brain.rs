//! The detector's whole once-a-second decision, with no I/O: mic snapshots,
//! settings and the recorder's state go in; which calls to offer notes for,
//! which calls ended, and auto-stop actions come out. `detect.rs` feeds it
//! from the OS; the timeline tests below feed it scripted seconds, so CI
//! covers detection and auto-stop end to end without a mic or a call.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use porridge_core::MeetingId;
use porridge_detect::{Browser, Event, Source, Tracker};

use crate::autostop::{Action, AutoStop, Recording, Tick};
use crate::settings::Settings;

/// A brief mic drop (switching devices, rejoining) isn't the end of a call.
pub const GRACE: Duration = Duration::from_secs(10);
/// A mic test or a voice search shouldn't prompt.
pub const HOLD: Duration = Duration::from_secs(5);
/// How long `PORRIDGE_FAKE_CALL` pretends a call is on.
pub const FAKE_CALL_FOR: Duration = Duration::from_secs(60);

pub struct Brain {
    tracker: Tracker,
    /// Carried until auto-stop gets a tick (it skips ticks while the
    /// recorder is busy starting or stopping).
    ended: Vec<Source>,
    slept: bool,
    /// Calls the consent message was already sent to, per note.
    consented: HashSet<(MeetingId, Source)>,
}

/// One second of the outside world.
pub struct Input<'a> {
    pub now: Instant,
    /// Meeting apps using the mic (Porridge itself already left out).
    pub present: &'a HashSet<Source>,
    pub settings: &'a Settings,
    /// `None` when the recorder is busy; `Some(None)` when not recording.
    pub recording: Option<Option<Recording>>,
    /// The Mac slept since the last second.
    pub slept: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Output {
    /// Calls that just started and the settings want a prompt for. The
    /// caller still checks a browser for a Meet tab, and skips the prompt
    /// if a recording is running by then.
    pub offer: Vec<Source>,
    /// Calls that just ended.
    pub ended: Vec<Source>,
    pub actions: Vec<Action>,
    /// Post the consent message in this call's chat, for this note. Once per
    /// note and call, whether the note started from the prompt or the call
    /// began while it was already recording.
    pub consent: Vec<(MeetingId, Source)>,
}

impl Default for Brain {
    fn default() -> Self {
        Self {
            tracker: Tracker::new(HOLD, GRACE),
            ended: Vec::new(),
            slept: false,
            consented: HashSet::new(),
        }
    }
}

impl Brain {
    /// `autostop` is `None` if its lock is unavailable; then, like a busy
    /// recorder, the ended calls and sleep are kept for the next second.
    pub fn step(&mut self, autostop: Option<&mut AutoStop>, i: Input<'_>) -> Output {
        let mut out = Output::default();
        self.slept |= i.slept;
        for e in self.tracker.update(i.now, i.present) {
            match e {
                // Every call is tracked (auto-stop needs to know when it
                // ends); the settings only decide whether to prompt.
                Event::Started(s) if wants_prompt(i.settings, s) => out.offer.push(s),
                Event::Started(_) => {}
                Event::Ended(s) => {
                    out.ended.push(s);
                    self.ended.push(s);
                }
            }
        }
        if let Some(Some(rec)) = &i.recording
            && i.settings.consent.post_in_chat
            && !rec.paused
        {
            let mut calls: Vec<Source> = self.tracker.active().copied().collect();
            calls.sort_by_key(|s| format!("{s:?}"));
            for s in calls {
                if can_post_consent(s) && self.consented.insert((rec.meeting_id, s)) {
                    out.consent.push((rec.meeting_id, s));
                }
            }
        }
        if let (Some(recording), Some(autostop)) = (i.recording, autostop) {
            out.actions = autostop.tick(Tick {
                now: i.now,
                recording,
                present: i.present,
                ended: &self.ended,
                enabled: i.settings.detection.auto_stop,
                slept: self.slept,
            });
            self.ended.clear();
            self.slept = false;
        }
        out
    }
}

/// Calls whose chat Porridge can post in (Meet comes with PRE-71).
pub fn can_post_consent(s: Source) -> bool {
    matches!(s, Source::Zoom)
}

pub fn wants_prompt(settings: &Settings, s: Source) -> bool {
    let d = &settings.detection;
    d.detect_meetings
        && match s {
            Source::Zoom => d.zoom,
            Source::Browser(_) => d.meet,
        }
}

/// What to call a call, or `None` if it isn't one (a browser using the mic
/// with no Meet call open). A browser that can't be checked (Firefox, or
/// Automation permission refused) is offered with a generic label.
/// `meet_open` asks a browser whether a Meet call is open.
pub fn label(s: Source, meet_open: impl FnOnce(Browser) -> Option<bool>) -> Option<String> {
    match s {
        Source::Zoom => Some("Zoom".into()),
        Source::Browser(b) => match meet_open(b) {
            Some(true) => Some("Google Meet".into()),
            Some(false) => None,
            None => Some(format!("a call in {}", short(b))),
        },
    }
}

fn short(b: Browser) -> &'static str {
    match b {
        Browser::Chrome => "Chrome",
        Browser::Edge => "Edge",
        Browser::Brave => "Brave",
        other => other.name(),
    }
}

/// Dev builds: `PORRIDGE_FAKE_CALL=zoom` pretends Zoom is on a call for the
/// first minute after launch, to try the prompt without joining one.
pub fn fake_call(var: Option<&str>, since_launch: Duration) -> Option<Source> {
    (var == Some("zoom") && since_launch < FAKE_CALL_FOR).then_some(Source::Zoom)
}

/// The Mac slept if more than 30 s of sleep was added since the last check.
pub fn slept(before: Option<Duration>, after: Option<Duration>) -> bool {
    matches!((before, after), (Some(b), Some(a)) if a.saturating_sub(b) > Duration::from_secs(30))
}

#[cfg(test)]
mod timeline {
    //! Scripted seconds through `Brain` + `AutoStop`, the same pair the app
    //! runs. Each test reads like a call: who's on the mic each second, what
    //! the recorder is doing, and what Porridge should do.

    use super::*;
    use crate::autostop::Reason;
    use porridge_core::MeetingId;

    const ZOOM: Source = Source::Zoom;
    const CHROME: Source = Source::Browser(Browser::Chrome);

    struct Run {
        brain: Brain,
        autostop: AutoStop,
        t0: Instant,
        settings: Settings,
        note: MeetingId,
        /// The note is recording from this second (Take notes clicked).
        recording_from: Option<u64>,
        stopped_at: Option<u64>,
        /// Seconds the recorder is busy (auto-stop skips them).
        busy: Vec<u64>,
        /// Seconds the other people are heard on system audio.
        others_talk: Vec<u64>,
        slept_at: Vec<u64>,
        log: Vec<(u64, String)>,
    }

    fn run() -> Run {
        Run {
            brain: Brain::default(),
            autostop: AutoStop::new(
                Duration::from_secs(15),
                Duration::from_secs(900),
                Duration::from_secs(8),
            ),
            t0: Instant::now(),
            settings: Settings::default(),
            note: MeetingId::now_v7(),
            recording_from: None,
            stopped_at: None,
            busy: Vec::new(),
            others_talk: Vec::new(),
            slept_at: Vec::new(),
            log: Vec::new(),
        }
    }

    impl Run {
        /// Runs seconds `from..to` with `on_mic` using the mic.
        fn seconds(&mut self, from: u64, to: u64, on_mic: &[Source]) -> &mut Self {
            let present: HashSet<Source> = on_mic.iter().copied().collect();
            for sec in from..to {
                let recording = match (self.recording_from, self.stopped_at) {
                    (Some(start), None) if sec >= start => {
                        let last_heard =
                            self.others_talk.iter().copied().filter(|t| *t <= sec).max();
                        Some(Recording {
                            meeting_id: self.note,
                            paused: false,
                            quiet_for: Duration::ZERO, // the user's mic hears the room
                            others_quiet_for: Some(Duration::from_secs(
                                sec - last_heard.unwrap_or(start).max(start),
                            )),
                        })
                    }
                    _ => None,
                };
                let snapshot = (!self.busy.contains(&sec)).then_some(recording);
                let out = self.brain.step(
                    Some(&mut self.autostop),
                    Input {
                        now: self.t0 + Duration::from_secs(sec),
                        present: &present,
                        settings: &self.settings,
                        recording: snapshot,
                        slept: self.slept_at.contains(&sec),
                    },
                );
                for s in out.offer {
                    self.log.push((sec, format!("offer {s:?}")));
                }
                for s in out.ended {
                    self.log.push((sec, format!("ended {s:?}")));
                }
                for (id, s) in out.consent {
                    assert_eq!(id, self.note);
                    self.log.push((sec, format!("consent {s:?}")));
                }
                for a in out.actions {
                    match a {
                        Action::Show(c) => {
                            self.log.push((sec, format!("countdown {:?}", c.reason)))
                        }
                        Action::Hide => self.log.push((sec, "hide countdown".into())),
                        Action::Stop(id) => {
                            assert_eq!(id, self.note);
                            self.stopped_at = Some(sec);
                            self.log.push((sec, "stop".into()));
                        }
                    }
                }
            }
            self
        }

        fn take_notes_at(&mut self, sec: u64) -> &mut Self {
            self.recording_from = Some(sec);
            self
        }

        fn at(&self, what: &str) -> Option<u64> {
            self.log.iter().find(|(_, w)| w == what).map(|(s, _)| *s)
        }

        fn never(&self, what: &str) -> bool {
            !self.log.iter().any(|(_, w)| w.starts_with(what))
        }
    }

    #[test]
    fn zoom_call_prompts_then_stops_after_it_ends() {
        let mut r = run();
        r.seconds(0, 6, &[ZOOM]);
        assert_eq!(r.at("offer Zoom"), Some(5), "after 5 s on the mic");
        r.take_notes_at(6)
            .seconds(6, 60, &[ZOOM])
            .seconds(60, 100, &[]);
        // Last on the mic at second 59.
        assert_eq!(r.at("ended Zoom"), Some(69), "10 s grace");
        assert_eq!(
            r.at(&format!("countdown {:?}", Reason::CallEnded(ZOOM))),
            Some(69)
        );
        assert_eq!(r.at("stop"), Some(84), "15 s countdown");
    }

    #[test]
    fn prompts_off_still_stops_a_call_recorded_by_hand() {
        let mut r = run();
        r.settings.detection.zoom = false;
        r.take_notes_at(0)
            .seconds(0, 60, &[ZOOM])
            .seconds(60, 100, &[]);
        assert!(r.never("offer"));
        assert_eq!(r.at("stop"), Some(84));
    }

    #[test]
    fn detection_off_still_auto_stops_but_auto_stop_off_does_not() {
        let mut r = run();
        r.settings.detection.detect_meetings = false;
        r.take_notes_at(0)
            .seconds(0, 60, &[CHROME])
            .seconds(60, 100, &[]);
        assert!(r.never("offer"));
        assert_eq!(r.at("stop"), Some(84));

        let mut r = run();
        r.settings.detection.auto_stop = false;
        r.take_notes_at(0)
            .seconds(0, 60, &[ZOOM])
            .seconds(60, 200, &[]);
        assert!(r.never("countdown") && r.never("stop"));
    }

    #[test]
    fn a_short_mic_drop_is_not_the_end() {
        let mut r = run();
        r.take_notes_at(0)
            .seconds(0, 30, &[ZOOM])
            .seconds(30, 38, &[])
            .seconds(38, 120, &[ZOOM]);
        assert!(r.never("ended") && r.never("countdown"));
    }

    #[test]
    fn the_end_is_kept_while_the_recorder_is_busy() {
        let mut r = run();
        r.busy = (68..75).collect();
        r.take_notes_at(0)
            .seconds(0, 60, &[ZOOM])
            .seconds(60, 100, &[]);
        assert_eq!(r.at("ended Zoom"), Some(69));
        assert_eq!(
            r.at(&format!("countdown {:?}", Reason::CallEnded(ZOOM))),
            Some(75)
        );
        assert_eq!(r.at("stop"), Some(90));
    }

    #[test]
    fn people_still_talking_delays_the_countdown() {
        let mut r = run();
        r.others_talk = (0..75).collect();
        r.take_notes_at(0)
            .seconds(0, 60, &[ZOOM])
            .seconds(60, 110, &[]);
        assert_eq!(r.at("ended Zoom"), Some(69));
        assert_eq!(
            r.at(&format!("countdown {:?}", Reason::CallEnded(ZOOM))),
            Some(82),
            "8 s after they went quiet"
        );
    }

    #[test]
    fn a_meet_tab_call_and_a_zoom_call_end_separately() {
        let mut r = run();
        r.take_notes_at(0)
            .seconds(0, 60, &[ZOOM, CHROME])
            .seconds(60, 120, &[CHROME]);
        assert!(r.never("countdown"), "Chrome is still on the call");
        r.seconds(120, 160, &[]);
        assert!(r.at("stop").is_some());
    }

    #[test]
    fn sleep_stops_even_if_the_recorder_was_busy_that_second() {
        let mut r = run();
        r.busy = vec![30];
        r.slept_at = vec![30];
        r.take_notes_at(0).seconds(0, 40, &[ZOOM]);
        assert_eq!(r.at("stop"), Some(31));
    }

    #[test]
    fn browser_on_the_mic_without_a_meet_tab_isnt_a_call() {
        assert_eq!(label(CHROME, |_| Some(false)), None);
        assert_eq!(
            label(CHROME, |_| Some(true)).as_deref(),
            Some("Google Meet")
        );
        assert_eq!(
            label(Source::Browser(Browser::Firefox), |_| None).as_deref(),
            Some("a call in Firefox")
        );
        assert_eq!(
            label(ZOOM, |_| panic!("Zoom needs no check")).as_deref(),
            Some("Zoom")
        );
    }

    #[test]
    fn per_app_toggles() {
        let mut s = Settings::default();
        assert!(wants_prompt(&s, ZOOM) && wants_prompt(&s, CHROME));
        s.detection.meet = false;
        assert!(wants_prompt(&s, ZOOM) && !wants_prompt(&s, CHROME));
        s.detection.detect_meetings = false;
        assert!(!wants_prompt(&s, ZOOM));
    }

    #[test]
    fn the_fake_call_ends_after_a_minute() {
        assert_eq!(fake_call(Some("zoom"), Duration::from_secs(59)), Some(ZOOM));
        assert_eq!(fake_call(Some("zoom"), Duration::from_secs(60)), None);
        assert_eq!(fake_call(None, Duration::ZERO), None);
        assert_eq!(fake_call(Some("meet"), Duration::ZERO), None);
    }

    #[test]
    fn sleep_needs_more_than_30_s_of_it() {
        let s = |x| Some(Duration::from_secs(x));
        assert!(!slept(s(100), s(110)));
        assert!(slept(s(100), s(200)));
        assert!(!slept(None, s(200)));
    }

    fn count(r: &Run, what: &str) -> usize {
        r.log.iter().filter(|(_, w)| w == what).count()
    }

    #[test]
    fn consent_is_posted_once_when_notes_start_in_a_zoom_call() {
        let mut r = run();
        r.settings.consent.post_in_chat = true;
        r.seconds(0, 6, &[ZOOM])
            .take_notes_at(6)
            .seconds(6, 60, &[ZOOM]);
        assert_eq!(r.at("consent Zoom"), Some(6));
        assert_eq!(count(&r, "consent Zoom"), 1);
    }

    #[test]
    fn consent_is_posted_when_the_call_starts_after_the_note() {
        let mut r = run();
        r.settings.consent.post_in_chat = true;
        r.take_notes_at(0)
            .seconds(0, 10, &[])
            .seconds(10, 40, &[ZOOM]);
        assert_eq!(r.at("consent Zoom"), Some(15), "once the call has held 5 s");
        assert_eq!(count(&r, "consent Zoom"), 1);
    }

    #[test]
    fn no_consent_when_off_or_in_a_browser_call_and_it_waits_for_a_busy_recorder() {
        let mut r = run(); // off by default
        r.seconds(0, 6, &[ZOOM])
            .take_notes_at(6)
            .seconds(6, 30, &[ZOOM]);
        assert!(r.never("consent"));

        let mut r = run();
        r.settings.consent.post_in_chat = true;
        r.seconds(0, 6, &[CHROME])
            .take_notes_at(6)
            .seconds(6, 30, &[CHROME]);
        assert!(r.never("consent"), "Meet comes with PRE-71");

        let mut r = run();
        r.settings.consent.post_in_chat = true;
        r.busy = (6..9).collect();
        r.seconds(0, 6, &[ZOOM])
            .take_notes_at(6)
            .seconds(6, 30, &[ZOOM]);
        assert_eq!(r.at("consent Zoom"), Some(9), "waits for the recorder");
    }
}
