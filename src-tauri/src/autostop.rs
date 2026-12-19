//! When to stop a recording by itself (PRE-69): the call ended, nothing was
//! heard for a long time, or the Mac slept. Pure logic, fed once a second by
//! the detector thread (`detect.rs`); Rust owns the clock and the UI only
//! shows the countdown.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use porridge_core::MeetingId;
use porridge_detect::Source;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "source", rename_all = "snake_case")]
pub enum Reason {
    CallEnded(Source),
    Silence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Countdown {
    pub meeting_id: MeetingId,
    pub reason: Reason,
    pub deadline: Instant,
}

/// What the recorder looks like this tick.
#[derive(Debug, Clone, Copy)]
pub struct Recording {
    pub meeting_id: MeetingId,
    pub paused: bool,
    /// Nothing heard on any side for this long.
    pub quiet_for: Duration,
    /// The other people (system audio) quiet for this long, if recorded.
    pub others_quiet_for: Option<Duration>,
}

pub struct Tick<'a> {
    pub now: Instant,
    pub recording: Option<Recording>,
    /// Meeting apps using the mic right now (raw, no hold time).
    pub present: &'a HashSet<Source>,
    /// Calls the detector just saw end.
    pub ended: &'a [Source],
    /// Settings: stop by itself at all.
    pub enabled: bool,
    /// The Mac slept since the last tick.
    pub slept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Show(Countdown),
    Hide,
    Stop(MeetingId),
}

pub struct AutoStop {
    wait: Duration,
    silence: Duration,
    /// Other people must also be quiet this long before a call counts as
    /// ended (in case muting releases the mic).
    others_quiet: Duration,
    meeting: Option<MeetingId>,
    seen: HashSet<Source>,
    /// Calls from this recording that ended and haven't come back. Kept
    /// across ticks, so a moment of sound right after the end doesn't lose
    /// the stop.
    ended: HashSet<Source>,
    /// "Keep recording" after a call ended: no more call-end stops.
    kept: bool,
    /// Silence is counted from no earlier than this (resume, Keep recording).
    quiet_floor: Option<Instant>,
    was_paused: bool,
    countdown: Option<Countdown>,
}

impl AutoStop {
    pub fn new(wait: Duration, silence: Duration, others_quiet: Duration) -> Self {
        Self {
            wait,
            silence,
            others_quiet,
            meeting: None,
            seen: HashSet::new(),
            ended: HashSet::new(),
            kept: false,
            quiet_floor: None,
            was_paused: false,
            countdown: None,
        }
    }

    pub fn silence(&self) -> Duration {
        self.silence
    }

    pub fn countdown(&self) -> Option<Countdown> {
        self.countdown
    }

    /// The user chose "Keep recording".
    pub fn keep(&mut self, now: Instant) -> Option<Action> {
        let c = self.countdown.take()?;
        match c.reason {
            Reason::CallEnded(_) => self.kept = true,
            Reason::Silence => self.quiet_floor = Some(now),
        }
        Some(Action::Hide)
    }

    pub fn tick(&mut self, t: Tick<'_>) -> Vec<Action> {
        let mut out = Vec::new();
        let Some(rec) = t.recording else {
            self.reset(None, &mut out);
            return out;
        };
        if self.meeting != Some(rec.meeting_id) {
            self.reset(Some(rec.meeting_id), &mut out);
            self.quiet_floor = Some(t.now);
        }
        self.seen.extend(t.present.iter().copied());
        self.ended
            .extend(t.ended.iter().filter(|s| self.seen.contains(s)).copied());
        self.ended.retain(|s| !t.present.contains(s));

        if !t.enabled {
            if self.countdown.take().is_some() {
                out.push(Action::Hide);
            }
            return out;
        }
        // Asleep, nobody could see a countdown: stop now.
        if t.slept && !rec.paused {
            self.countdown = None;
            out.push(Action::Stop(rec.meeting_id));
            return out;
        }
        if rec.paused {
            self.was_paused = true;
            if self.countdown.take().is_some() {
                out.push(Action::Hide);
            }
            return out;
        }
        if self.was_paused {
            // Quiet while paused isn't silence in the meeting.
            self.was_paused = false;
            self.quiet_floor = Some(t.now);
        }
        let quiet = match self.quiet_floor {
            Some(floor) => rec.quiet_for.min(t.now.saturating_duration_since(floor)),
            None => rec.quiet_for,
        };

        if let Some(c) = self.countdown {
            let back = match c.reason {
                Reason::CallEnded(s) => t.present.contains(&s),
                Reason::Silence => quiet < self.silence,
            };
            if back {
                self.countdown = None;
                out.push(Action::Hide);
            } else if t.now >= c.deadline {
                self.countdown = None;
                out.push(Action::Stop(c.meeting_id));
            }
            return out;
        }

        let others_quiet = rec.others_quiet_for.is_none_or(|q| q >= self.others_quiet);
        let call_over = !self.kept
            && others_quiet
            && !self.ended.is_empty()
            && !self.seen.iter().any(|s| t.present.contains(s));
        let reason = if call_over {
            self.ended.iter().next().copied().map(Reason::CallEnded)
        } else if quiet >= self.silence {
            Some(Reason::Silence)
        } else {
            None
        };
        if let Some(reason) = reason {
            let c = Countdown {
                meeting_id: rec.meeting_id,
                reason,
                deadline: t.now + self.wait,
            };
            self.countdown = Some(c);
            out.push(Action::Show(c));
        }
        out
    }

    fn reset(&mut self, meeting: Option<MeetingId>, out: &mut Vec<Action>) {
        if self.meeting == meeting {
            return;
        }
        self.meeting = meeting;
        self.seen.clear();
        self.ended.clear();
        self.kept = false;
        self.quiet_floor = None;
        self.was_paused = false;
        if self.countdown.take().is_some() {
            out.push(Action::Hide);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use porridge_detect::Browser;

    const ZOOM: Source = Source::Zoom;

    struct Sim {
        a: AutoStop,
        t0: Instant,
        id: MeetingId,
    }

    fn sim() -> Sim {
        Sim {
            a: AutoStop::new(
                Duration::from_secs(15),
                Duration::from_secs(900),
                Duration::from_secs(10),
            ),
            t0: Instant::now(),
            id: MeetingId::now_v7(),
        }
    }

    struct At<'a> {
        secs: u64,
        present: &'a [Source],
        ended: &'a [Source],
        quiet: u64,
        others_quiet: Option<u64>,
        paused: bool,
        enabled: bool,
        slept: bool,
        id: Option<MeetingId>,
    }

    impl Sim {
        fn at(&self, secs: u64) -> At<'static> {
            At {
                secs,
                present: &[],
                ended: &[],
                quiet: 0,
                others_quiet: Some(60),
                paused: false,
                enabled: true,
                slept: false,
                id: Some(self.id),
            }
        }
        fn run(&mut self, at: At<'_>) -> Vec<Action> {
            let present: HashSet<Source> = at.present.iter().copied().collect();
            let now = self.t0 + Duration::from_secs(at.secs);
            self.a.tick(Tick {
                now,
                recording: at.id.map(|meeting_id| Recording {
                    meeting_id,
                    paused: at.paused,
                    quiet_for: Duration::from_secs(at.quiet),
                    others_quiet_for: at.others_quiet.map(Duration::from_secs),
                }),
                present: &present,
                ended: at.ended,
                enabled: at.enabled,
                slept: at.slept,
            })
        }
    }

    fn shown(actions: &[Action]) -> Option<Reason> {
        actions.iter().find_map(|a| match a {
            Action::Show(c) => Some(c.reason),
            _ => None,
        })
    }

    #[test]
    fn call_end_counts_down_then_stops_this_meeting() {
        let mut s = sim();
        assert!(
            s.run(At {
                present: &[ZOOM],
                ..s.at(0)
            })
            .is_empty()
        );
        let a = s.run(At {
            ended: &[ZOOM],
            ..s.at(20)
        });
        assert_eq!(shown(&a), Some(Reason::CallEnded(ZOOM)));
        assert!(s.run(s.at(30)).is_empty(), "still counting");
        assert_eq!(s.run(s.at(35)), [Action::Stop(s.id)]);
    }

    #[test]
    fn keep_recording_cancels_and_no_more_call_end_stops() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        s.run(At {
            ended: &[ZOOM],
            ..s.at(20)
        });
        assert_eq!(s.a.keep(s.t0 + Duration::from_secs(22)), Some(Action::Hide));
        s.run(At {
            present: &[ZOOM],
            ..s.at(30)
        });
        assert!(
            s.run(At {
                ended: &[ZOOM],
                ..s.at(60)
            })
            .is_empty()
        );
        assert!(s.run(s.at(100)).is_empty());
    }

    #[test]
    fn the_call_coming_back_cancels() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        s.run(At {
            ended: &[ZOOM],
            ..s.at(20)
        });
        assert_eq!(
            s.run(At {
                present: &[ZOOM],
                ..s.at(25)
            }),
            [Action::Hide]
        );
        assert!(
            s.run(At {
                present: &[ZOOM],
                ..s.at(40)
            })
            .is_empty()
        );
    }

    #[test]
    fn a_call_not_seen_during_this_recording_doesnt_stop_it() {
        let mut s = sim();
        let meet = Source::Browser(Browser::Chrome);
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        assert!(
            s.run(At {
                present: &[ZOOM],
                ended: &[meet],
                ..s.at(20)
            })
            .is_empty()
        );
    }

    #[test]
    fn other_people_still_talking_means_just_muted() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        assert!(
            s.run(At {
                ended: &[ZOOM],
                others_quiet: Some(2),
                ..s.at(20)
            })
            .is_empty()
        );
    }

    #[test]
    fn sound_right_after_the_call_only_delays_the_countdown() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        assert!(
            s.run(At {
                ended: &[ZOOM],
                others_quiet: Some(2),
                ..s.at(20)
            })
            .is_empty()
        );
        assert!(
            s.run(At {
                others_quiet: Some(5),
                ..s.at(23)
            })
            .is_empty()
        );
        assert_eq!(
            shown(&s.run(At {
                others_quiet: Some(10),
                ..s.at(28)
            })),
            Some(Reason::CallEnded(ZOOM))
        );
    }

    #[test]
    fn turned_off_means_no_stops() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            enabled: false,
            ..s.at(0)
        });
        assert!(
            s.run(At {
                ended: &[ZOOM],
                enabled: false,
                ..s.at(20)
            })
            .is_empty()
        );
        assert!(
            s.run(At {
                quiet: 2000,
                enabled: false,
                ..s.at(2000)
            })
            .is_empty()
        );
        assert!(
            s.run(At {
                slept: true,
                enabled: false,
                ..s.at(2001)
            })
            .is_empty()
        );
    }

    #[test]
    fn a_different_meeting_resets_and_is_never_stopped_by_the_old_countdown() {
        let mut s = sim();
        s.run(At {
            present: &[ZOOM],
            ..s.at(0)
        });
        s.run(At {
            ended: &[ZOOM],
            ..s.at(20)
        });
        let other = MeetingId::now_v7();
        assert_eq!(
            s.run(At {
                id: Some(other),
                ..s.at(25)
            }),
            [Action::Hide]
        );
        assert!(
            s.run(At {
                id: Some(other),
                ..s.at(40)
            })
            .is_empty()
        );
    }

    #[test]
    fn silence_counts_down_and_sound_cancels() {
        let mut s = sim();
        s.run(s.at(0));
        assert!(
            s.run(At {
                quiet: 899,
                ..s.at(899)
            })
            .is_empty()
        );
        assert_eq!(
            shown(&s.run(At {
                quiet: 900,
                ..s.at(900)
            })),
            Some(Reason::Silence)
        );
        assert_eq!(
            s.run(At {
                quiet: 0,
                ..s.at(905)
            }),
            [Action::Hide]
        );
        s.run(At {
            quiet: 900,
            ..s.at(1805)
        });
        assert_eq!(
            s.run(At {
                quiet: 915,
                ..s.at(1820)
            }),
            [Action::Stop(s.id)]
        );
    }

    #[test]
    fn a_long_pause_isnt_silence_and_keep_restarts_the_clock() {
        let mut s = sim();
        s.run(s.at(0));
        assert!(
            s.run(At {
                quiet: 1200,
                paused: true,
                ..s.at(1200)
            })
            .is_empty()
        );
        assert!(
            s.run(At {
                quiet: 1201,
                ..s.at(1201)
            })
            .is_empty(),
            "resumed: clock restarts"
        );
        assert_eq!(
            shown(&s.run(At {
                quiet: 2101,
                ..s.at(2101)
            })),
            Some(Reason::Silence)
        );
        s.a.keep(s.t0 + Duration::from_secs(2102));
        assert!(
            s.run(At {
                quiet: 2200,
                ..s.at(2200)
            })
            .is_empty()
        );
    }

    #[test]
    fn sleep_stops_right_away() {
        let mut s = sim();
        s.run(s.at(0));
        assert_eq!(
            s.run(At {
                slept: true,
                ..s.at(5)
            }),
            [Action::Stop(s.id)]
        );
    }
}
