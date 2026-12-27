//! A live recording: audio sources → speech-to-text → the UI and the store.
//!
//! Each channel (mic = "Me", system audio = "Them") runs two tasks:
//! - a pump that reads 100 ms chunks from the capture, reports the level, and
//!   forwards audio to the provider unless the recording is paused;
//! - a reader that turns provider events into UI events and saves final
//!   segments. Final mic segments that repeat what the system channel just
//!   said (speakers bleeding into the mic) are dropped.
//!
//! A watchdog warns when neither channel has heard anything for 30 s.
//! Nothing here touches Tauri, so it is tested with fake sources and a fake
//! provider; `commands` wires it to the real capture, Deepgram and events.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use notabo_core::{Channel, MeetingId, TranscriptSegment, echo, name_label, speaker_label};

use crate::talking::Talking;
use notabo_stt::SttProvider;
use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// Below this level a chunk counts as silence.
const HEARING_DBFS: f32 = -55.0;
/// "Not hearing audio" after this long without sound on both channels.
pub const SILENCE_WARNING: Duration = Duration::from_secs(30);
/// How many recent final segments of each side are kept for echo checks.
const ECHO_HISTORY: usize = 40;
/// How long stopping waits for the provider's last final results.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Events sent to the UI (as the `recording` Tauri event).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveEvent {
    /// Interim text replaces the channel's previous interim line; final text
    /// is appended. A final with empty text just clears the interim line
    /// (used when an echo is dropped).
    Transcript {
        meeting_id: MeetingId,
        channel: Channel,
        speaker: Option<String>,
        start_ms: u64,
        end_ms: u64,
        text: String,
        is_final: bool,
    },
    /// 0.0 (silence) to 1.0 (loud), about ten times a second per channel.
    Level {
        channel: Channel,
        level: f32,
    },
    /// Part of a "Me" line already sent turned out to be an echo of the call:
    /// `text` is what's left of it. Empty removes the line.
    Trimmed {
        meeting_id: MeetingId,
        start_ms: u64,
        text: String,
    },
    State {
        meeting_id: MeetingId,
        state: RecordingState,
    },
    /// `message: None` clears the warning.
    Warning {
        message: Option<String>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    Recording,
    Paused,
    Stopped,
}

pub type Sink = Arc<dyn Fn(LiveEvent) + Send + Sync>;
pub type Saver = Arc<dyn Fn(Save) + Send + Sync>;

/// What a session has for the note.
#[derive(Clone, Copy)]
pub enum Save<'a> {
    Line(&'a TranscriptSegment),
    /// A saved "Me" line, and what's left of it without the echo.
    Trim(&'a TranscriptSegment, &'a str),
    /// Whose voice a speaker label is, or that it isn't clear after all.
    Voice(&'a str, Option<&'a str>),
}
/// Called once if the session ends on its own (provider gave up, capture
/// died), so the owner can tear it down as if the user pressed Stop.
pub type OnFailed = Arc<dyn Fn() + Send + Sync>;
/// Gets every chunk exactly as it's sent to transcription (paused audio
/// isn't), to save the audio. Dropped when the session stops.
pub type Tap = Arc<dyn Fn(Channel, &[i16]) + Send + Sync>;

/// One audio channel: its chunks, plus whatever must stay alive while they
/// flow (the capture handle; dropping it stops the capture).
pub struct Source {
    pub channel: Channel,
    pub chunks: mpsc::Receiver<Vec<i16>>,
    pub guard: Box<dyn Any + Send>,
}

pub fn level(dbfs: f32) -> f32 {
    if dbfs.is_finite() {
        ((dbfs + 60.0) / 60.0).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub struct Session {
    pub meeting_id: MeetingId,
    pub started: Instant,
    paused: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
    pumps: Vec<JoinHandle<()>>,
    readers: Vec<JoinHandle<()>>,
    watchdog: JoinHandle<()>,
    sink: Sink,
    /// Milliseconds since `started` when any side, and each side, last heard sound.
    heard: Arc<AtomicU64>,
    heard_by: Vec<(Channel, Arc<AtomicU64>)>,
}

impl Session {
    /// `offset_ms` shifts every timestamp, so a resumed note's new lines
    /// come after the ones already saved. `talking` puts names on the other
    /// people's lines.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        meeting_id: MeetingId,
        offset_ms: u64,
        sources: Vec<Source>,
        provider: Arc<dyn SttProvider>,
        save: Saver,
        sink: Sink,
        on_failed: OnFailed,
        tap: Option<Tap>,
        talking: Option<Arc<Talking>>,
    ) -> Result<Self, String> {
        let failed_once = Arc::new(AtomicBool::new(false));
        let on_failed: OnFailed = Arc::new(move || {
            if !failed_once.swap(true, Ordering::Relaxed) {
                on_failed();
            }
        });
        let paused = Arc::new(AtomicBool::new(false));
        let (stop, stop_rx) = watch::channel(false);
        let started = Instant::now();
        // Milliseconds since `started` when each side last heard sound.
        let heard = Arc::new(AtomicU64::new(0));
        let recent = Arc::<Mutex<Recent>>::default();

        let mut pumps = Vec::new();
        let mut readers = Vec::new();
        let mut heard_by = Vec::new();
        for source in sources {
            let side = Arc::new(AtomicU64::new(0));
            heard_by.push((source.channel, side.clone()));
            let (audio_tx, events) = provider
                .start_stream(source.channel)
                .await
                .map_err(|e| e.to_string())?;
            pumps.push(tokio::spawn(pump(
                source,
                audio_tx,
                paused.clone(),
                stop_rx.clone(),
                [heard.clone(), side],
                started,
                sink.clone(),
                on_failed.clone(),
                tap.clone(),
                talking.clone(),
            )));
            readers.push(tokio::spawn(read(
                meeting_id,
                offset_ms,
                events,
                recent.clone(),
                save.clone(),
                sink.clone(),
                talking.clone(),
            )));
        }
        let watchdog = tokio::spawn(watch_silence(
            heard.clone(),
            started,
            paused.clone(),
            stop_rx,
            sink.clone(),
            SILENCE_WARNING,
        ));
        sink(LiveEvent::State {
            meeting_id,
            state: RecordingState::Recording,
        });
        Ok(Self {
            meeting_id,
            started,
            paused,
            stop,
            pumps,
            readers,
            watchdog,
            sink,
            heard,
            heard_by,
        })
    }

    /// How long nothing has been heard on any side.
    pub fn quiet_for(&self) -> std::time::Duration {
        quiet(&self.heard, self.started)
    }

    /// How long the other people (system audio) have been quiet, if that
    /// side is being recorded.
    pub fn others_quiet_for(&self) -> Option<std::time::Duration> {
        self.heard_by
            .iter()
            .find(|(c, _)| *c == Channel::System)
            .map(|(_, h)| quiet(h, self.started))
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
        (self.sink)(LiveEvent::State {
            meeting_id: self.meeting_id,
            state: if paused {
                RecordingState::Paused
            } else {
                RecordingState::Recording
            },
        });
    }

    /// Stops capturing, waits briefly for the provider's last final results,
    /// and reports `Stopped`.
    pub async fn stop(self) {
        let _ = self.stop.send(true);
        for p in self.pumps {
            let _ = p.await;
        }
        // Audio senders are gone, so the provider flushes and closes.
        let drain = async {
            for r in self.readers {
                let _ = r.await;
            }
        };
        let _ = tokio::time::timeout(DRAIN_TIMEOUT, drain).await;
        self.watchdog.abort();
        (self.sink)(LiveEvent::Warning { message: None });
        (self.sink)(LiveEvent::State {
            meeting_id: self.meeting_id,
            state: RecordingState::Stopped,
        });
    }
}

fn quiet(heard: &AtomicU64, started: Instant) -> std::time::Duration {
    let now = started.elapsed().as_millis() as u64;
    std::time::Duration::from_millis(now.saturating_sub(heard.load(Ordering::Relaxed)))
}

#[allow(clippy::too_many_arguments)]
async fn pump(
    mut source: Source,
    audio: notabo_stt::AudioSender,
    paused: Arc<AtomicBool>,
    mut stop: watch::Receiver<bool>,
    heard: [Arc<AtomicU64>; 2],
    started: Instant,
    sink: Sink,
    on_failed: OnFailed,
    tap: Option<Tap>,
    talking: Option<Arc<Talking>>,
) {
    loop {
        let chunk = tokio::select! {
            _ = stop.changed() => break,
            c = source.chunks.recv() => match c {
                Some(c) => c,
                None => {
                    sink(LiveEvent::Error {
                        message: "The audio source stopped unexpectedly".into(),
                    });
                    on_failed();
                    break;
                }
            },
        };
        let db = notabo_audio::level_dbfs(&chunk);
        if db > HEARING_DBFS {
            let at = started.elapsed().as_millis() as u64;
            for h in &heard {
                h.store(at, Ordering::Relaxed);
            }
        }
        sink(LiveEvent::Level {
            channel: source.channel,
            level: if paused.load(Ordering::Relaxed) {
                0.0
            } else {
                level(db)
            },
        });
        // While paused nothing is sent; the provider keeps the connection
        // alive on its own.
        let live = !paused.load(Ordering::Relaxed);
        if live && let Some(tap) = &tap {
            tap(source.channel, &chunk);
        }
        if live
            && source.channel == Channel::System
            && let Some(talking) = &talking
        {
            talking.sent(chunk.len());
        }
        if live && audio.send(chunk).await.is_err() {
            sink(LiveEvent::Error {
                message: "Transcription stopped unexpectedly".into(),
            });
            on_failed();
            break;
        }
    }
    drop(source.guard);
}

async fn read(
    meeting_id: MeetingId,
    offset_ms: u64,
    mut events: notabo_stt::EventReceiver,
    recent: Arc<Mutex<Recent>>,
    save: Saver,
    sink: Sink,
    talking: Option<Arc<Talking>>,
) {
    // The voices whose name is known, as last saved.
    let mut known: HashMap<String, String> = HashMap::new();
    while let Some(event) = events.recv().await {
        let e = match event {
            Ok(e) => e,
            Err(err) => {
                sink(LiveEvent::Error {
                    message: format!("Transcription: {err}"),
                });
                continue;
            }
        };
        // Who the meeting app showed talking, else the voice's number.
        let name = talking
            .as_ref()
            .filter(|_| e.is_final && e.channel == Channel::System)
            .and_then(|t| t.who(e.speaker.as_deref(), e.start_ms, e.end_ms));
        let voice = e.speaker.as_deref().map(|s| speaker_label(s, offset_ms));
        let whose = talking
            .as_ref()
            .filter(|_| e.is_final && e.channel == Channel::System)
            .and_then(|t| t.voice(e.speaker.as_deref()?));
        let mut seg = TranscriptSegment {
            meeting_id,
            channel: e.channel,
            speaker: match name {
                Some(name) => Some(name_label(&name)),
                None => voice.clone(),
            },
            person_id: None,
            name: None,
            start_ms: e.start_ms + offset_ms,
            end_ms: e.end_ms + offset_ms,
            text: e.text,
            is_final: e.is_final,
        };
        // Held until the line is saved, so the other side can't look at it
        // in between.
        let mut recent = recent.lock().unwrap();
        match seg.channel {
            Channel::System => recent.theirs(&seg, &save, &sink),
            Channel::Mic => recent.mine(&mut seg),
        }
        if seg.is_final {
            if !seg.text.trim().is_empty() {
                save(Save::Line(&seg));
            }
            if seg.channel == Channel::System
                && let Some(voice) = voice
                && known.get(&voice) != whose.as_ref()
            {
                save(Save::Voice(&voice, whose.as_deref()));
                match whose {
                    Some(name) => known.insert(voice, name),
                    None => known.remove(&voice),
                };
            }
        }
        sink(LiveEvent::Transcript {
            meeting_id,
            channel: seg.channel,
            speaker: seg.speaker,
            start_ms: seg.start_ms,
            end_ms: seg.end_ms,
            text: seg.text,
            is_final: seg.is_final,
        });
    }
}

/// The latest lines, to find echoes: on speakers the mic hears the call too.
#[derive(Default)]
struct Recent {
    system: VecDeque<TranscriptSegment>,
    /// What they're saying now, not final yet.
    saying: Option<TranscriptSegment>,
    /// The mic's lines as heard, and what was kept of each.
    mic: VecDeque<(TranscriptSegment, String)>,
    /// The mic hears the call.
    speakers: bool,
}

impl Recent {
    /// Takes what the call just said out of a mic line.
    fn mine(&mut self, seg: &mut TranscriptSegment) {
        let heard = seg.clone();
        let mut system: Vec<_> = self.system.iter().cloned().collect();
        // Final lines wait for their final words; see `theirs`.
        system.extend(self.saying.clone().filter(|_| !seg.is_final));
        seg.text = echo::own_words(seg, &system, self.speakers);
        if seg.is_final {
            push(&mut self.mic, (heard, seg.text.clone()));
        }
    }

    /// Something the call said. The mic's line with its echo can come first, so
    /// those are looked at again.
    fn theirs(&mut self, seg: &TranscriptSegment, save: &Saver, sink: &Sink) {
        if !seg.is_final {
            self.saying = Some(seg.clone());
            return;
        }
        self.saying = None;
        push(&mut self.system, seg.clone());
        let system = self.system.make_contiguous();
        self.speakers |= echo::on_speakers(self.mic.iter().map(|(heard, _)| heard), system);
        for (heard, kept) in &mut self.mic {
            let text = echo::own_words(heard, system, self.speakers);
            if text.len() >= kept.len() {
                continue;
            }
            let shown = TranscriptSegment {
                text: std::mem::replace(kept, text.clone()),
                ..heard.clone()
            };
            save(Save::Trim(&shown, &text));
            sink(LiveEvent::Trimmed {
                meeting_id: shown.meeting_id,
                start_ms: shown.start_ms,
                text,
            });
        }
    }
}

fn push<T>(list: &mut VecDeque<T>, item: T) {
    list.push_back(item);
    if list.len() > ECHO_HISTORY {
        list.pop_front();
    }
}

async fn watch_silence(
    heard: Arc<AtomicU64>,
    started: Instant,
    paused: Arc<AtomicBool>,
    mut stop: watch::Receiver<bool>,
    sink: Sink,
    limit: Duration,
) {
    let mut warned = false;
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            _ = stop.changed() => return,
            _ = tick.tick() => {}
        }
        let now = started.elapsed().as_millis() as u64;
        let quiet = now.saturating_sub(heard.load(Ordering::Relaxed));
        let silent = !paused.load(Ordering::Relaxed) && quiet >= limit.as_millis() as u64;
        if silent != warned {
            warned = silent;
            sink(LiveEvent::Warning {
                message: silent.then(|| {
                    "Not hearing audio. Check that the right microphone is selected and the call isn't muted."
                        .to_string()
                }),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use notabo_stt::{AudioSender, EventReceiver, SttError, SttEvent};

    /// Emits one final segment per non-silent chunk, with `text` per channel.
    struct FakeProvider {
        mic_text: &'static str,
        system_text: &'static str,
    }

    #[async_trait]
    impl SttProvider for FakeProvider {
        async fn start_stream(
            &self,
            channel: Channel,
        ) -> Result<(AudioSender, EventReceiver), SttError> {
            let (audio_tx, mut audio_rx) = mpsc::channel::<Vec<i16>>(64);
            let (event_tx, event_rx) = mpsc::channel(64);
            let text = match channel {
                Channel::Mic => self.mic_text,
                Channel::System => self.system_text,
            };
            tokio::spawn(async move {
                let mut t = 0;
                while let Some(chunk) = audio_rx.recv().await {
                    t += 100;
                    if chunk.iter().any(|&s| s != 0) {
                        let ev = SttEvent {
                            channel,
                            speaker: Some("speaker_0".into()),
                            start_ms: t - 100,
                            end_ms: t,
                            text: text.into(),
                            is_final: true,
                        };
                        let _ = event_tx.send(Ok(ev)).await;
                    }
                }
            });
            Ok((audio_tx, event_rx))
        }
    }

    type Voices = Arc<Mutex<Vec<(String, Option<String>)>>>;

    struct Harness {
        failed: Arc<Mutex<u32>>,
        events: Arc<Mutex<Vec<LiveEvent>>>,
        saved: Arc<Mutex<Vec<TranscriptSegment>>>,
        voices: Voices,
        mic: mpsc::Sender<Vec<i16>>,
        system: mpsc::Sender<Vec<i16>>,
        session: Session,
    }

    async fn harness(provider: FakeProvider) -> Harness {
        harness_at(provider, 0).await
    }

    async fn harness_at(provider: FakeProvider, offset_ms: u64) -> Harness {
        harness_with(provider, offset_ms, None, None).await
    }

    async fn harness_with(
        provider: FakeProvider,
        offset_ms: u64,
        tap: Option<Tap>,
        talking: Option<Arc<Talking>>,
    ) -> Harness {
        let failed: Arc<Mutex<u32>> = Arc::default();
        let fl = failed.clone();
        let events: Arc<Mutex<Vec<LiveEvent>>> = Arc::default();
        let saved: Arc<Mutex<Vec<TranscriptSegment>>> = Arc::default();
        let (mic, mic_rx) = mpsc::channel(16);
        let (system, system_rx) = mpsc::channel(16);
        let ev = events.clone();
        let sv = saved.clone();
        let voices = Voices::default();
        let vc = voices.clone();
        let session = Session::start(
            MeetingId::nil(),
            offset_ms,
            vec![
                Source {
                    channel: Channel::System,
                    chunks: system_rx,
                    guard: Box::new(()),
                },
                Source {
                    channel: Channel::Mic,
                    chunks: mic_rx,
                    guard: Box::new(()),
                },
            ],
            Arc::new(provider),
            Arc::new(move |s| match s {
                Save::Line(s) => sv.lock().unwrap().push(s.clone()),
                Save::Trim(line, text) => {
                    let mut saved = sv.lock().unwrap();
                    let at = saved
                        .iter()
                        .position(|s| {
                            (s.start_ms, &s.text) == (line.start_ms, &line.text)
                                && s.channel == Channel::Mic
                        })
                        .expect("saved before");
                    saved[at].text = text.into();
                    saved.retain(|s| !s.text.is_empty());
                }
                Save::Voice(v, n) => vc.lock().unwrap().push((v.into(), n.map(String::from))),
            }),
            Arc::new(move |e| ev.lock().unwrap().push(e)),
            Arc::new(move || *fl.lock().unwrap() += 1),
            tap,
            talking,
        )
        .await
        .unwrap();
        Harness {
            failed,
            events,
            saved,
            voices,
            mic,
            system,
            session,
        }
    }

    fn loud() -> Vec<i16> {
        vec![8_000; 1_600]
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn transcribes_saves_and_stops() {
        let h = harness(FakeProvider {
            mic_text: "hello from me",
            system_text: "hello from them",
        })
        .await;
        h.mic.send(loud()).await.unwrap();
        h.system.send(loud()).await.unwrap();
        settle().await;
        h.session.stop().await;

        let saved = h.saved.lock().unwrap().clone();
        assert_eq!(saved.len(), 2, "{saved:?}");
        assert!(
            saved
                .iter()
                .any(|s| s.channel == Channel::Mic && s.text == "hello from me")
        );
        let events = h.events.lock().unwrap().clone();
        assert!(matches!(
            events.first(),
            Some(LiveEvent::State {
                state: RecordingState::Recording,
                ..
            })
        ));
        assert!(matches!(
            events.last(),
            Some(LiveEvent::State {
                state: RecordingState::Stopped,
                ..
            })
        ));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, LiveEvent::Level { level, .. } if *level > 0.5))
        );
    }

    #[tokio::test]
    async fn paused_audio_is_not_transcribed() {
        let h = harness(FakeProvider {
            mic_text: "secret",
            system_text: "secret too",
        })
        .await;
        h.session.set_paused(true);
        h.mic.send(loud()).await.unwrap();
        settle().await;
        assert!(h.saved.lock().unwrap().is_empty());
        h.session.set_paused(false);
        h.mic.send(loud()).await.unwrap();
        settle().await;
        h.session.stop().await;
        assert_eq!(h.saved.lock().unwrap().len(), 1);
        assert!(h.events.lock().unwrap().iter().any(|e| matches!(
            e,
            LiveEvent::State {
                state: RecordingState::Paused,
                ..
            }
        )));
    }

    #[tokio::test]
    async fn speaker_echo_on_the_mic_is_dropped() {
        let h = harness(FakeProvider {
            mic_text: "we should ship the new pricing next week",
            system_text: "we should ship the new pricing next week",
        })
        .await;
        h.system.send(loud()).await.unwrap();
        settle().await;
        h.mic.send(loud()).await.unwrap();
        settle().await;
        h.session.stop().await;
        let saved = h.saved.lock().unwrap().clone();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0].channel, Channel::System);
    }

    #[tokio::test]
    async fn an_echo_that_comes_before_its_source_is_taken_back() {
        for (mic_text, left) in [
            ("we should ship the new pricing next week", ""),
            (
                "we should ship the new pricing next week hang on is it ready",
                "Hang on is it ready",
            ),
        ] {
            let h = harness(FakeProvider {
                mic_text,
                system_text: "we should ship the new pricing next week",
            })
            .await;
            // Twice, so it's clear that the mic hears the call.
            h.mic.send(loud()).await.unwrap();
            h.mic.send(loud()).await.unwrap();
            settle().await;
            assert_eq!(
                h.saved.lock().unwrap()[0].text,
                mic_text,
                "nothing to compare with"
            );
            h.system.send(loud()).await.unwrap();
            settle().await;
            h.session.stop().await;
            let saved = h.saved.lock().unwrap().clone();
            let mine: Vec<_> = saved.iter().filter(|s| s.channel == Channel::Mic).collect();
            assert_eq!(mine.len(), if left.is_empty() { 0 } else { 2 });
            assert!(mine.iter().all(|s| s.text == left), "{mine:?}");
            assert!(h.events.lock().unwrap().iter().any(
                |e| matches!(e, LiveEvent::Trimmed { start_ms: 0, text, .. } if text == left)
            ));
        }
    }

    #[tokio::test]
    async fn resumed_notes_continue_the_timeline() {
        let h = harness_at(
            FakeProvider {
                mic_text: "second take",
                system_text: "",
            },
            60_000,
        )
        .await;
        h.mic.send(loud()).await.unwrap();
        settle().await;
        h.session.stop().await;
        let saved = h.saved.lock().unwrap().clone();
        assert_eq!((saved[0].start_ms, saved[0].end_ms), (60_000, 60_100));
        // Speaker numbers start over: not the first take's speaker 0.
        assert_eq!(saved[0].speaker.as_deref(), Some("speaker_0@60000"));
    }

    #[tokio::test]
    async fn lines_get_the_name_of_whoever_is_talking() {
        let talking = Arc::new(Talking::default());
        let h = harness_with(
            FakeProvider {
                mic_text: "mine",
                system_text: "theirs",
            },
            60_000,
            None,
            Some(talking.clone()),
        )
        .await;
        h.mic.send(loud()).await.unwrap();
        h.system.send(loud()).await.unwrap(); // nobody shown yet
        settle().await;
        // What isn't transcribed doesn't move the clock names are kept by.
        h.session.set_paused(true);
        settle().await;
        for _ in 0..12 {
            h.system.send(loud()).await.unwrap();
        }
        settle().await;
        h.session.set_paused(false);
        for _ in 0..10 {
            talking.look(vec!["Ada".into()]);
            h.system.send(loud()).await.unwrap();
            settle().await;
        }
        h.session.stop().await;
        let saved = h.saved.lock().unwrap().clone();
        let who = |c| {
            let lines = saved.iter().filter(move |s| s.channel == c);
            lines
                .map(|s| s.speaker.clone().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(who(Channel::Mic), ["speaker_0@60000"], "never named");
        let theirs = who(Channel::System);
        assert_eq!(theirs[0], "speaker_0@60000");
        assert_eq!(theirs[1..], vec!["name:Ada"; 10]);
        assert!(h.voices.lock().unwrap().is_empty(), "too little to be sure");
        assert_eq!(Arc::strong_count(&talking), 1, "the watcher can stop");
    }

    #[tokio::test]
    async fn a_voice_that_gets_a_name_is_saved_once_and_can_be_taken_back() {
        let talking = Arc::new(Talking::default());
        let h = harness_with(
            FakeProvider {
                mic_text: "mine",
                system_text: "theirs",
            },
            0,
            None,
            Some(talking.clone()),
        )
        .await;
        for (name, chunks) in [("Ada", 60), ("Dana", 30)] {
            for _ in 0..chunks {
                talking.look(vec![name.into()]);
                h.system.send(loud()).await.unwrap();
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        settle().await;
        h.session.stop().await;
        let voices = h.voices.lock().unwrap().clone();
        assert_eq!(
            voices,
            [
                ("speaker_0".to_string(), Some("Ada".to_string())),
                ("speaker_0".to_string(), None),
            ]
        );
    }

    #[tokio::test]
    async fn a_dead_source_reports_failure_once() {
        let h = harness(FakeProvider {
            mic_text: "a",
            system_text: "b",
        })
        .await;
        drop(h.mic);
        drop(h.system);
        settle().await;
        assert_eq!(*h.failed.lock().unwrap(), 1);
        h.session.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn warns_when_nothing_is_heard() {
        let events: Arc<Mutex<Vec<LiveEvent>>> = Arc::default();
        let ev = events.clone();
        let heard = Arc::new(AtomicU64::new(0));
        let (stop, stop_rx) = watch::channel(false);
        let task = tokio::spawn(watch_silence(
            heard,
            Instant::now(),
            Arc::default(),
            stop_rx,
            Arc::new(move |e| ev.lock().unwrap().push(e)),
            Duration::from_secs(2),
        ));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(events.lock().unwrap().is_empty(), "not yet");
        tokio::time::sleep(Duration::from_secs(2)).await;
        let _ = stop.send(true);
        let _ = task.await;
        let events = events.lock().unwrap();
        assert!(
            matches!(&events[..], [LiveEvent::Warning { message: Some(m) }] if m.contains("Not hearing")),
            "{events:?}"
        );
    }

    #[test]
    fn level_scale() {
        assert_eq!(level(f32::NEG_INFINITY), 0.0);
        assert_eq!(level(0.0), 1.0);
        assert!((level(-30.0) - 0.5).abs() < 1e-6);
    }

    #[tokio::test]
    async fn the_tap_gets_exactly_what_is_transcribed_and_is_dropped_on_stop() {
        struct Taps(Arc<Mutex<Vec<(Channel, i16)>>>);
        let got: Arc<Mutex<Vec<(Channel, i16)>>> = Arc::default();
        let taps = Arc::new(Taps(got.clone()));
        let weak = Arc::downgrade(&taps);
        let tap: Tap = Arc::new(move |c, s| taps.0.lock().unwrap().push((c, s[0])));
        let h = harness_with(
            FakeProvider {
                mic_text: "me",
                system_text: "them",
            },
            0,
            Some(tap),
            None,
        )
        .await;
        h.mic.send(vec![1; 1_600]).await.unwrap();
        settle().await;
        h.session.set_paused(true);
        settle().await;
        h.mic.send(vec![2; 1_600]).await.unwrap(); // paused: not sent, not saved
        settle().await;
        h.session.set_paused(false);
        settle().await;
        h.mic.send(vec![3; 1_600]).await.unwrap();
        h.system.send(vec![4; 1_600]).await.unwrap();
        settle().await;
        h.session.stop().await;

        let mut got = got.lock().unwrap().clone();
        got.sort_by_key(|(_, v)| *v);
        assert_eq!(
            got,
            [(Channel::Mic, 1), (Channel::Mic, 3), (Channel::System, 4)]
        );
        assert_eq!(h.saved.lock().unwrap().len(), 3, "same chunks transcribed");
        assert!(weak.upgrade().is_none(), "tap dropped, so files get closed");
    }
}
