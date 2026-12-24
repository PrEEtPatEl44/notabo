//! Notices when a call starts: which apps are using the microphone (per
//! process, from CoreAudio on macOS 14+), mapped to the meeting app or browser
//! that owns them, and a small state machine that turns snapshots into
//! `Started` / `Ended` events.
//!
//! The approach (resolve a helper process to its outermost `.app`) follows
//! anarlog's `crates/detect` (MIT, Copyright (c) 2023-present Fastrepl, Inc.);
//! the code here is new.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::Serialize;

#[cfg(target_os = "macos")]
mod macos;
pub mod meet;

/// Where a call can happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Zoom,
    Browser(Browser),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    Chrome,
    Arc,
    Edge,
    Brave,
    Safari,
    Firefox,
}

impl Source {
    /// The app's own bundle ID (its helpers' go on after it).
    pub fn bundle_id(self) -> &'static str {
        match self {
            Source::Zoom => "us.zoom.xos",
            Source::Browser(Browser::Chrome) => "com.google.Chrome",
            Source::Browser(Browser::Arc) => "company.thebrowser.Browser",
            Source::Browser(Browser::Edge) => "com.microsoft.edgemac",
            Source::Browser(Browser::Brave) => "com.brave.Browser",
            Source::Browser(Browser::Safari) => "com.apple.Safari",
            Source::Browser(Browser::Firefox) => "org.mozilla.firefox",
        }
    }

    pub fn app_name(self) -> &'static str {
        match self {
            Source::Zoom => "Zoom",
            Source::Browser(b) => b.name(),
        }
    }
}

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Browser::Chrome => "Google Chrome",
            Browser::Arc => "Arc",
            Browser::Edge => "Microsoft Edge",
            Browser::Brave => "Brave Browser",
            Browser::Safari => "Safari",
            Browser::Firefox => "Firefox",
        }
    }
}

/// A process using the microphone right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicUser {
    pub pid: i32,
    /// CoreAudio's bundle ID for the process (often a helper's).
    pub bundle_id: Option<String>,
    /// The outermost `.app` the executable lives in, e.g. `Google Chrome.app`.
    pub app_bundle: Option<String>,
}

/// Which meeting app or browser a mic user belongs to, if any.
pub fn classify(user: &MicUser) -> Option<Source> {
    let id = user.bundle_id.as_deref().unwrap_or("").to_ascii_lowercase();
    let app = user.app_bundle.as_deref().unwrap_or("");
    let by_id = |prefix: &str| id == prefix || id.starts_with(&format!("{prefix}."));
    if by_id("us.zoom.xos") || by_id("us.zoom") || app == "zoom.us.app" {
        return Some(Source::Zoom);
    }
    let browser = if by_id("com.google.chrome") || app == "Google Chrome.app" {
        Browser::Chrome
    } else if by_id("company.thebrowser.browser") || app == "Arc.app" {
        Browser::Arc
    } else if by_id("com.microsoft.edgemac") || app == "Microsoft Edge.app" {
        Browser::Edge
    } else if by_id("com.brave.browser") || app == "Brave Browser.app" {
        Browser::Brave
    } else if by_id("org.mozilla.firefox") || app == "Firefox.app" {
        Browser::Firefox
    } else if by_id("com.apple.safari") || app == "Safari.app" || id == "com.apple.webkit.gpu" {
        // Safari's media runs in the system WebKit GPU process.
        Browser::Safari
    } else {
        return None;
    };
    Some(Source::Browser(browser))
}

/// The meeting apps and browsers using the mic, ignoring `own_pid` (Notabo
/// itself uses the mic while recording).
pub fn sources(users: &[MicUser], own_pid: i32) -> HashSet<Source> {
    users
        .iter()
        .filter(|u| u.pid != own_pid)
        .filter_map(classify)
        .collect()
}

/// Total time this Mac has spent asleep since boot: the clock that keeps
/// counting through sleep minus the one that doesn't (see `man
/// clock_gettime`). Not affected by changing the system clock. `None`
/// where this isn't supported.
pub fn time_asleep() -> Option<Duration> {
    #[cfg(target_os = "macos")]
    {
        let read = |clock| {
            let mut ts = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: ts is a valid out-pointer for clock_gettime.
            (unsafe { libc::clock_gettime(clock, &mut ts) } == 0)
                .then(|| Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32))
        };
        let awake_or_asleep = read(libc::CLOCK_MONOTONIC)?;
        let awake = read(libc::CLOCK_UPTIME_RAW)?;
        Some(awake_or_asleep.saturating_sub(awake))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Processes using the microphone now. Empty where this isn't supported.
pub fn mic_users() -> Result<Vec<MicUser>, String> {
    #[cfg(target_os = "macos")]
    {
        macos::mic_users()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(Vec::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "source", rename_all = "snake_case")]
pub enum Event {
    /// The source has used the mic continuously for the hold time.
    Started(Source),
    /// A started source released the mic (for longer than the grace time).
    Ended(Source),
}

/// Turns mic snapshots into events. A source must use the mic for `hold`
/// before it counts (a mic test or voice search shouldn't prompt), and must
/// be gone for `grace` before it ends (brief drops don't end a call).
pub struct Tracker {
    hold: Duration,
    grace: Duration,
    first_seen: HashMap<Source, Instant>,
    last_seen: HashMap<Source, Instant>,
    started: HashSet<Source>,
}

impl Tracker {
    pub fn new(hold: Duration, grace: Duration) -> Self {
        Self {
            hold,
            grace,
            first_seen: HashMap::new(),
            last_seen: HashMap::new(),
            started: HashSet::new(),
        }
    }

    pub fn update(&mut self, now: Instant, present: &HashSet<Source>) -> Vec<Event> {
        let mut events = Vec::new();
        for &s in present {
            self.last_seen.insert(s, now);
            let first = *self.first_seen.entry(s).or_insert(now);
            if !self.started.contains(&s) && now.duration_since(first) >= self.hold {
                self.started.insert(s);
                events.push(Event::Started(s));
            }
        }
        let gone: Vec<Source> = self
            .last_seen
            .iter()
            .filter(|(s, seen)| !present.contains(s) && now.duration_since(**seen) >= self.grace)
            .map(|(s, _)| *s)
            .collect();
        for s in gone {
            self.last_seen.remove(&s);
            self.first_seen.remove(&s);
            if self.started.remove(&s) {
                events.push(Event::Ended(s));
            }
        }
        // A source that blinked out before its hold restarts its clock.
        let blinked: Vec<Source> = self
            .first_seen
            .keys()
            .filter(|s| !present.contains(s) && !self.started.contains(s))
            .copied()
            .collect();
        for s in blinked {
            self.first_seen.remove(&s);
        }
        events
    }

    /// Sources that have started and not ended.
    pub fn active(&self) -> impl Iterator<Item = &Source> {
        self.started.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(pid: i32, id: &str, app: &str) -> MicUser {
        MicUser {
            pid,
            bundle_id: (!id.is_empty()).then(|| id.into()),
            app_bundle: (!app.is_empty()).then(|| app.into()),
        }
    }

    #[test]
    fn an_apps_own_bundle_id_is_recognised() {
        use Browser::*;
        let browsers = [Chrome, Arc, Edge, Brave, Safari, Firefox].map(Source::Browser);
        for s in browsers.into_iter().chain([Source::Zoom]) {
            let user = MicUser {
                pid: 1,
                bundle_id: Some(s.bundle_id().into()),
                app_bundle: None,
            };
            assert_eq!(classify(&user), Some(s));
        }
    }

    #[test]
    fn helpers_map_to_their_app() {
        assert_eq!(classify(&user(1, "us.zoom.xos", "")), Some(Source::Zoom));
        assert_eq!(
            classify(&user(2, "com.google.Chrome.helper", "Google Chrome.app")),
            Some(Source::Browser(Browser::Chrome))
        );
        assert_eq!(
            classify(&user(3, "", "Arc.app")),
            Some(Source::Browser(Browser::Arc))
        );
        assert_eq!(
            classify(&user(4, "com.apple.WebKit.GPU", "")),
            Some(Source::Browser(Browser::Safari))
        );
        assert_eq!(
            classify(&user(5, "com.apple.VoiceMemos", "VoiceMemos.app")),
            None
        );
        assert_eq!(
            classify(&user(6, "com.google.chromecast", "")),
            None,
            "prefix needs a dot"
        );
    }

    /// What CoreAudio reported on a real Mac (macOS 27) during the live
    /// checks in docs/TESTING.md: a solo Zoom meeting and a Meet in Brave.
    #[test]
    fn mic_users_seen_in_live_calls() {
        assert_eq!(
            classify(&user(66184, "us.zoom.xos", "zoom.us.app")),
            Some(Source::Zoom)
        );
        assert_eq!(
            classify(&user(
                12265,
                "com.brave.Browser.helper",
                "Brave Browser.app"
            )),
            Some(Source::Browser(Browser::Brave))
        );
        // Notabo's own capture shows up without a bundle id in dev builds.
        assert_eq!(classify(&user(67531, "", "")), None);
    }

    #[test]
    fn ignores_notabo_itself() {
        let users = [user(10, "us.zoom.xos", ""), user(99, "us.zoom.xos", "")];
        assert!(sources(&users[1..], 99).is_empty());
        assert_eq!(sources(&users, 99).len(), 1);
    }

    #[test]
    fn starts_after_hold_ends_after_grace_and_prompts_once() {
        let t0 = Instant::now();
        let s = |secs: u64| t0 + Duration::from_secs(secs);
        let zoom: HashSet<Source> = [Source::Zoom].into();
        let none = HashSet::new();
        let mut t = Tracker::new(Duration::from_secs(3), Duration::from_secs(5));

        assert!(t.update(s(0), &zoom).is_empty());
        assert!(t.update(s(2), &zoom).is_empty(), "not yet held for 3 s");
        assert_eq!(t.update(s(3), &zoom), [Event::Started(Source::Zoom)]);
        assert!(t.update(s(5), &zoom).is_empty(), "once per session");
        assert!(
            t.update(s(6), &none).is_empty(),
            "brief drop is within grace"
        );
        assert!(
            t.update(s(8), &zoom).is_empty(),
            "back: same session, no new prompt"
        );
        assert!(t.update(s(10), &none).is_empty());
        assert_eq!(t.update(s(15), &none), [Event::Ended(Source::Zoom)]);
        assert!(
            t.update(s(16), &zoom).is_empty(),
            "a new session needs the hold again"
        );
        assert_eq!(t.update(s(19), &zoom), [Event::Started(Source::Zoom)]);
    }

    #[test]
    fn a_short_blip_never_starts() {
        let t0 = Instant::now();
        let chrome: HashSet<Source> = [Source::Browser(Browser::Chrome)].into();
        let mut t = Tracker::new(Duration::from_secs(3), Duration::from_secs(5));
        assert!(t.update(t0, &chrome).is_empty());
        assert!(
            t.update(t0 + Duration::from_secs(1), &HashSet::new())
                .is_empty()
        );
        assert!(
            t.update(t0 + Duration::from_secs(2), &chrome).is_empty(),
            "clock restarted"
        );
        assert!(t.update(t0 + Duration::from_secs(4), &chrome).is_empty());
        assert_eq!(t.update(t0 + Duration::from_secs(5), &chrome).len(), 1);
        assert!(
            t.update(t0 + Duration::from_secs(30), &HashSet::new())
                .len()
                == 1
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod sleep_tests {
    #[test]
    fn time_asleep_is_stable_while_awake() {
        let a = super::time_asleep().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let b = super::time_asleep().unwrap();
        let drift = b.abs_diff(a);
        assert!(
            drift < std::time::Duration::from_millis(100),
            "{a:?} -> {b:?}"
        );
    }
}
