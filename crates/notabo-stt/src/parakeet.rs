//! Transcription on this Mac with Parakeet Ultra.
//!
//! The model needs a whole stretch of speech, so it can't stream. To show
//! words while someone talks, what they've said so far is transcribed again
//! about once a second and sent as interim text, which may change each time.
//! At a pause the sentence is transcribed once more and sent as final.
//!
//! The model runs in a small helper process (`native/parakeet`), which is
//! handed audio and returns words. No audio leaves the Mac.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use async_trait::async_trait;
use notabo_core::Channel;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, mpsc};

use crate::{AudioSender, EventReceiver, SAMPLE_RATE_HZ, SttError, SttEvent, SttProvider};

/// Room for the audio that arrives while the model loads (100 ms chunks).
const AUDIO_QUEUE: usize = 600;
/// New speech before the interim text is refreshed.
const REFRESH: usize = ms(800);
/// Kept from before the first loud chunk, so soft first sounds aren't lost.
const LEAD_IN: usize = ms(300);
/// Once this much is grey, finished sentences are settled without a pause.
const SETTLE: usize = ms(5_000);
/// Longer than this without a pause and the sentence is cut between words.
const LONGEST: usize = ms(15_000);
/// Never cut closer than this to the end: the last words aren't settled yet.
const UNSETTLED: usize = ms(1_500);
/// Sound but no words for this long is noise.
const NOISE: usize = ms(3_000);

const fn ms(ms: usize) -> usize {
    ms * SAMPLE_RATE_HZ as usize / 1_000
}

fn to_ms(samples: u64) -> u64 {
    samples * 1_000 / u64::from(SAMPLE_RATE_HZ)
}

/// A word and when it was said, in seconds from the start of the audio.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Word(pub String, pub f64, pub f64);

#[async_trait]
trait Transcriber: Send + Sync {
    async fn words(&self, pcm: &[i16]) -> Result<Vec<Word>, SttError>;
}

pub struct ParakeetConfig {
    /// The built `notabo-parakeet` helper.
    pub helper: PathBuf,
    /// The folder with the Core ML model.
    pub model: PathBuf,
}

/// Both sides of a call share one loaded model.
pub struct ParakeetProvider {
    engine: Arc<dyn Transcriber>,
}

impl ParakeetProvider {
    /// Starts loading the model. Audio sent meanwhile is kept.
    pub fn new(config: ParakeetConfig) -> Result<Self, SttError> {
        for (path, what) in [
            (&config.helper, "The local transcription helper"),
            (&config.model, "The Parakeet Ultra model"),
        ] {
            if !path.exists() {
                return Err(SttError::NotConfigured(format!(
                    "{what} isn't at {}",
                    path.display()
                )));
            }
        }
        Ok(Self {
            engine: Arc::new(Helper {
                process: Mutex::new(Some(Process::start(&config)?)),
                config,
            }),
        })
    }
}

#[async_trait]
impl SttProvider for ParakeetProvider {
    async fn start_stream(
        &self,
        channel: Channel,
    ) -> Result<(AudioSender, EventReceiver), SttError> {
        let (audio_tx, audio_rx) = mpsc::channel(AUDIO_QUEUE);
        let (event_tx, event_rx) = mpsc::channel(64);
        tokio::spawn(run(channel, self.engine.clone(), audio_rx, event_tx));
        Ok((audio_tx, event_rx))
    }
}

struct Process {
    // Held so the helper is killed with it.
    _child: Child,
    stdin: ChildStdin,
    stdout: tokio::io::Lines<BufReader<ChildStdout>>,
    ready: bool,
    next: u32,
}

#[derive(Deserialize)]
struct Reply {
    id: Option<u32>,
    #[serde(default)]
    ready: bool,
    words: Option<Vec<Word>>,
    error: Option<String>,
}

impl Process {
    fn start(config: &ParakeetConfig) -> Result<Self, SttError> {
        let mut child = Command::new(&config.helper)
            .arg(&config.model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| SttError::Connection(format!("couldn't start the helper: {e}")))?;
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        Ok(Self {
            _child: child,
            stdin: stdin.expect("piped"),
            stdout: BufReader::new(stdout.expect("piped")).lines(),
            ready: false,
            next: 0,
        })
    }

    async fn reply(&mut self) -> Result<Reply, SttError> {
        let line = self
            .stdout
            .next_line()
            .await
            .map_err(|e| SttError::Connection(e.to_string()))?
            .ok_or_else(|| SttError::Connection("the helper stopped".into()))?;
        serde_json::from_str(&line).map_err(|e| SttError::Provider(e.to_string()))
    }

    async fn words(&mut self, pcm: &[i16]) -> Result<Vec<Word>, SttError> {
        if !self.ready {
            let reply = self.reply().await?;
            if !reply.ready {
                return Err(SttError::Provider(reply.error.unwrap_or_default()));
            }
            self.ready = true;
        }
        self.next = self.next.wrapping_add(1);
        let mut request = Vec::with_capacity(8 + pcm.len() * 2);
        request.extend(self.next.to_le_bytes());
        request.extend((pcm.len() as u32).to_le_bytes());
        request.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
        let sent = async {
            self.stdin.write_all(&request).await?;
            self.stdin.flush().await
        };
        sent.await
            .map_err(|e| SttError::Connection(format!("the helper stopped: {e}")))?;
        let reply = self.reply().await?;
        match (reply.id == Some(self.next), reply.words, reply.error) {
            (true, Some(words), _) => Ok(words),
            (_, _, Some(e)) => Err(SttError::Provider(e)),
            _ => Err(SttError::Provider("unexpected reply".into())),
        }
    }
}

struct Helper {
    config: ParakeetConfig,
    /// `None` after it broke, so the next request starts a new one.
    process: Mutex<Option<Process>>,
}

#[async_trait]
impl Transcriber for Helper {
    async fn words(&self, pcm: &[i16]) -> Result<Vec<Word>, SttError> {
        let mut slot = self.process.lock().await;
        // Out of the slot while in use: a broken or half-read helper is
        // dropped, never reused.
        let mut process = match slot.take() {
            Some(p) => p,
            None => Process::start(&self.config)?,
        };
        let words = process.words(pcm).await?;
        *slot = Some(process);
        Ok(words)
    }
}

/// What's being said right now on one side.
struct Speech {
    /// Quieter than this isn't speech meant for the call (dBFS).
    threshold: f32,
    /// Quiet for this long ends the sentence.
    pause: usize,
    /// Samples since the stream started.
    now: u64,
    /// The sentence so far, or the lead-in while nobody talks.
    pcm: Vec<i16>,
    talking: bool,
    quiet: usize,
    fresh: usize,
}

impl Speech {
    fn new(channel: Channel) -> Self {
        // The mic also hears the room and the speakers, so it needs more
        // level. Its sentences end a little later, so that the other side's
        // line is there first when it repeats what the speakers played.
        let (threshold, pause) = match channel {
            Channel::Mic => (-46.0, ms(900)),
            Channel::System => (-55.0, ms(600)),
        };
        Self {
            threshold,
            pause,
            now: 0,
            pcm: Vec::new(),
            talking: false,
            quiet: 0,
            fresh: 0,
        }
    }

    /// When `pcm` starts, in samples since the stream started.
    fn start(&self) -> u64 {
        self.now - self.pcm.len() as u64
    }

    /// Adds audio. True once the sentence is over.
    fn push(&mut self, chunk: &[i16]) -> bool {
        self.now += chunk.len() as u64;
        self.pcm.extend_from_slice(chunk);
        let loud = level(chunk) > self.threshold;
        if !self.talking {
            if !loud {
                self.keep_last(LEAD_IN);
                return false;
            }
            self.talking = true;
            self.fresh = 0;
        }
        self.quiet = if loud { 0 } else { self.quiet + chunk.len() };
        self.fresh += chunk.len();
        self.quiet >= self.pause
    }

    fn keep_last(&mut self, samples: usize) {
        self.pcm.drain(..self.pcm.len().saturating_sub(samples));
    }

    /// The sentence is dealt with; wait for the next one.
    fn rest(&mut self) {
        self.talking = false;
        self.quiet = 0;
        self.fresh = 0;
        self.keep_last(LEAD_IN);
    }
}

fn level(chunk: &[i16]) -> f32 {
    let sum: f64 = chunk.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (10.0 * (sum / chunk.len().max(1) as f64 / (32_768.0 * 32_768.0)).log10()) as f32
}

/// Between which words to cut a sentence that goes on and on: the longest
/// gap that's neither too early nor in the unsettled end. Returns how many
/// words come before it and the sample to cut at.
fn cut(words: &[Word], len: usize) -> Option<(usize, usize)> {
    let rate = f64::from(SAMPLE_RATE_HZ);
    let last = (len - UNSETTLED) as f64 / rate;
    words
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0].2 >= last / 3.0 && w[1].1 <= last)
        .max_by(|(_, a), (_, b)| (a[1].1 - a[0].2).total_cmp(&(b[1].1 - b[0].2)))
        .map(|(i, w)| (i + 1, ((w[0].2 + w[1].1) / 2.0 * rate) as usize))
}

/// Where the last sentence that's safely over ends, in the same terms.
fn sentence_end(words: &[Word], len: usize) -> Option<(usize, usize)> {
    let rate = f64::from(SAMPLE_RATE_HZ);
    let last = (len - UNSETTLED) as f64 / rate;
    words
        .windows(2)
        .enumerate()
        .rev()
        .find(|(_, w)| w[0].0.ends_with(['.', '?', '!']) && w[1].1 <= last)
        .map(|(i, w)| (i + 1, ((w[0].2 + w[1].1) / 2.0 * rate) as usize))
}

struct Out {
    channel: Channel,
    events: mpsc::Sender<Result<SttEvent, SttError>>,
}

impl Out {
    async fn send(&self, words: &[Word], start: u64, is_final: bool) {
        let at = |s: f64| to_ms(start) + (s * 1_000.0) as u64;
        let _ = self
            .events
            .send(Ok(SttEvent {
                channel: self.channel,
                speaker: None,
                start_ms: at(words.first().map_or(0.0, |w| w.1)),
                end_ms: at(words.last().map_or(0.0, |w| w.2)),
                text: words
                    .iter()
                    .map(|w| w.0.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                is_final,
            }))
            .await;
    }

    /// One final line per sentence, so each gets its own time and speaker.
    async fn finish(&self, words: &[Word], start: u64) {
        // An empty line clears the interim text.
        if words.is_empty() {
            return self.send(&[], start, true).await;
        }
        for line in words.split_inclusive(|w| w.0.ends_with(['.', '?', '!'])) {
            self.send(line, start, true).await;
        }
    }

    async fn fail(&self, e: SttError) {
        let _ = self.events.send(Err(e)).await;
    }
}

async fn run(
    channel: Channel,
    engine: Arc<dyn Transcriber>,
    mut audio: mpsc::Receiver<Vec<i16>>,
    events: mpsc::Sender<Result<SttEvent, SttError>>,
) {
    let out = Out { channel, events };
    let mut speech = Speech::new(channel);
    while let Some(first) = audio.recv().await {
        // Everything that came in while the model was busy.
        let mut chunks = vec![first];
        while let Ok(more) = audio.try_recv() {
            chunks.push(more);
        }
        for chunk in chunks {
            if speech.push(&chunk) {
                match engine.words(&speech.pcm).await {
                    Ok(words) => out.finish(&words, speech.start()).await,
                    Err(e) => out.fail(e).await,
                }
                speech.rest();
            }
        }
        if !speech.talking || speech.fresh < REFRESH {
            continue;
        }
        speech.fresh = 0;
        let len = speech.pcm.len();
        let words = match engine.words(&speech.pcm).await {
            Ok(words) => words,
            Err(e) => {
                out.fail(e).await;
                speech.rest();
                continue;
            }
        };
        let silent = len as f64 / f64::from(SAMPLE_RATE_HZ) - words.last().map_or(0.0, |w| w.2);
        if silent * 1_000.0 > to_ms(NOISE as u64) as f64 {
            // There's sound, but nobody is talking (any more).
            out.finish(&words, speech.start()).await;
            speech.rest();
        } else if let Some((n, at)) = (len > SETTLE)
            .then(|| sentence_end(&words, len))
            .flatten()
            .or_else(|| (len > LONGEST).then(|| cut(&words, len)).flatten())
        {
            out.finish(&words[..n], speech.start()).await;
            // What's left stays grey, so nothing disappears meanwhile.
            out.send(&words[n..], speech.start(), false).await;
            speech.pcm.drain(..at);
        } else if !words.is_empty() {
            out.send(&words, speech.start(), false).await;
        }
    }
    if speech.talking {
        match engine.words(&speech.pcm).await {
            Ok(words) => out.finish(&words, speech.start()).await,
            Err(e) => out.fail(e).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Hears" one word for each half second of loud audio.
    struct Fake;

    #[async_trait]
    impl Transcriber for Fake {
        async fn words(&self, pcm: &[i16]) -> Result<Vec<Word>, SttError> {
            Ok(pcm
                .chunks(ms(500))
                .enumerate()
                .filter(|(_, c)| c.len() == ms(500) && level(c) > -30.0)
                .map(|(i, _)| Word("word".into(), i as f64 * 0.5 + 0.1, i as f64 * 0.5 + 0.4))
                .collect())
        }
    }

    async fn hear(channel: Channel, parts: &[(i16, usize)]) -> Vec<SttEvent> {
        let (tx, rx) = mpsc::channel(AUDIO_QUEUE);
        let (etx, mut erx) = mpsc::channel(1_000);
        let task = tokio::spawn(run(channel, Arc::new(Fake), rx, etx));
        for &(loud, tenths) in parts {
            for _ in 0..tenths {
                tx.send(vec![loud; ms(100)]).await.unwrap();
                // One at a time, as in a call.
                while tx.capacity() < AUDIO_QUEUE {
                    tokio::task::yield_now().await;
                }
            }
        }
        drop(tx);
        task.await.unwrap();
        let mut all = Vec::new();
        while let Some(e) = erx.recv().await {
            all.push(e.unwrap());
        }
        all
    }

    fn count(events: &[SttEvent], is_final: bool) -> usize {
        events
            .iter()
            .filter(|e| e.is_final == is_final)
            .map(|e| e.text.split_whitespace().count())
            .sum()
    }

    #[tokio::test]
    async fn words_show_while_talking_and_settle_at_a_pause() {
        let e = hear(Channel::System, &[(0, 10), (8_000, 30), (0, 10)]).await;
        assert!(!e[0].is_final && !e[0].text.is_empty(), "{e:?}");
        let last = e.last().unwrap();
        assert!(last.is_final && !last.text.is_empty(), "{e:?}");
        assert_eq!(e.iter().filter(|e| e.is_final).count(), 1);
        // It started a second in.
        assert!((700..1_600).contains(&last.start_ms), "{last:?}");
        assert!(last.end_ms <= 4_200, "{last:?}");
    }

    #[tokio::test]
    async fn silence_and_the_faint_room_say_nothing() {
        assert!(hear(Channel::System, &[(0, 50)]).await.is_empty());
        // About -56 dBFS: speakers heard faintly by the mic.
        assert!(hear(Channel::Mic, &[(50, 50)]).await.is_empty());
    }

    #[tokio::test]
    async fn noise_without_words_ends_with_an_empty_line_at_most() {
        // Loud enough to listen to, but the model hears no words.
        let e = hear(Channel::System, &[(300, 80)]).await;
        assert_eq!(count(&e, true) + count(&e, false), 0, "{e:?}");
    }

    #[tokio::test]
    async fn talking_without_a_pause_is_cut_and_nothing_is_lost_or_repeated() {
        let e = hear(Channel::System, &[(8_000, 400), (0, 10)]).await;
        let finals: Vec<_> = e.iter().filter(|e| e.is_final).collect();
        assert!(finals.len() >= 3, "{}", finals.len());
        let words = count(&e, true);
        assert!((76..=80).contains(&words), "{words} of 80 words");
        for w in finals.windows(2) {
            assert!(w[0].end_ms <= w[1].start_ms, "{w:?}");
        }
    }

    #[tokio::test]
    async fn stopping_mid_sentence_keeps_it() {
        let e = hear(Channel::Mic, &[(8_000, 20)]).await;
        assert!(count(&e, true) >= 3, "{e:?}");
    }

    #[tokio::test]
    async fn each_sentence_is_its_own_line() {
        let (tx, mut rx) = mpsc::channel(10);
        let out = Out {
            channel: Channel::System,
            events: tx,
        };
        let w = |t: &str, s: f64| Word(t.into(), s, s + 0.3);
        out.finish(&[w("Hi.", 0.0), w("All", 1.0), w("good?", 1.5)], 16_000)
            .await;
        let a = rx.recv().await.unwrap().unwrap();
        let b = rx.recv().await.unwrap().unwrap();
        assert_eq!(
            (a.text.as_str(), a.start_ms, a.end_ms),
            ("Hi.", 1_000, 1_300)
        );
        assert_eq!((b.text.as_str(), b.start_ms), ("All good?", 2_000));
    }

    #[test]
    fn only_sentences_that_are_over_are_settled_early() {
        let w = |t: &str, s: f64| Word(t.into(), s, s + 0.4);
        let words = [w("Hi.", 0.0), w("So", 2.0), w("yes.", 3.0), w("And", 5.6)];
        // "yes." is too close to the end: "And" may still change.
        assert_eq!(sentence_end(&words, ms(6_000)), Some((1, ms(1_200))));
        assert_eq!(sentence_end(&words, ms(7_500)), Some((3, ms(4_500))));
        assert_eq!(sentence_end(&words[1..2], ms(6_000)), None);
    }

    #[test]
    fn a_missing_model_is_explained() {
        let e = ParakeetProvider::new(ParakeetConfig {
            helper: "/bin/cat".into(),
            model: "/nowhere".into(),
        })
        .err()
        .unwrap();
        assert!(e.to_string().contains("model isn't at /nowhere"), "{e}");
    }
}
