//! Deepgram live (streaming) transcription.
//!
//! One WebSocket per audio channel. Audio goes up as 16 kHz mono `linear16`
//! frames; `Results` messages come back as interim and final transcripts.
//!
//! Reconnects: audio that hasn't been covered by a final result yet is kept in
//! a replay buffer. After a dropped connection, Porridge reconnects with
//! backoff, replays that audio, and offsets the new connection's timestamps so
//! the transcript timeline stays continuous.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use porridge_core::{Channel, speaker_label};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest, http::HeaderValue};
use url::Url;

use crate::token::TokenSource;
use crate::{AudioSender, EventReceiver, SAMPLE_RATE_HZ, SttError, SttEvent, SttProvider};

pub const DEFAULT_URL: &str = "wss://api.deepgram.com/v1/listen";
pub const DEFAULT_MODEL: &str = "nova-3";

/// Deepgram closes a connection after ~10 s without audio; keep it alive sooner.
const KEEPALIVE_EVERY: Duration = Duration::from_secs(5);
/// Longest stretch of unconfirmed audio kept for replay (2 minutes).
const MAX_REPLAY_SAMPLES: usize = SAMPLE_RATE_HZ as usize * 120;
/// Waits between consecutive failed connections; one more failure gives up.
pub const DEFAULT_RECONNECT_BACKOFF_MS: [u64; 6] = [250, 500, 1_000, 2_000, 4_000, 8_000];

/// How the provider authenticates to Deepgram.
#[derive(Clone)]
pub enum DeepgramAuth {
    /// A Deepgram API key used directly (`Token` scheme). For local
    /// development and tests only: the key sits on the machine.
    ApiKey(String),
    /// Short-lived tokens (`Bearer` scheme) from a [`TokenSource`], normally a
    /// Porridge server. The provider key never leaves the server.
    Tokens(Arc<dyn TokenSource>),
}

impl std::fmt::Debug for DeepgramAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print secrets.
        f.write_str(match self {
            Self::ApiKey(_) => "ApiKey(<redacted>)",
            Self::Tokens(_) => "Tokens(..)",
        })
    }
}

#[derive(Debug, Clone)]
pub struct DeepgramConfig {
    pub auth: DeepgramAuth,
    pub model: String,
    /// BCP-47 language, e.g. `en`, or `multi` to detect it as people speak.
    /// `None` means English: that's Deepgram's default.
    pub language: Option<String>,
    /// Words to boost (names, product terms). Sent as repeated `keyterm` params.
    pub keyterms: Vec<String>,
    /// Label speakers. Meant for the system ("Them") channel.
    pub diarize: bool,
    pub url: String,
    /// Backoff before each consecutive reconnect attempt.
    pub reconnect_backoff: Vec<Duration>,
}

impl DeepgramConfig {
    /// Uses a Deepgram API key directly (development only).
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_auth(DeepgramAuth::ApiKey(api_key.into()))
    }

    /// Uses short-lived tokens from `source`, e.g. a [`ServerTokenSource`](crate::token::ServerTokenSource).
    pub fn with_token_source(source: Arc<dyn TokenSource>) -> Self {
        Self::with_auth(DeepgramAuth::Tokens(source))
    }

    pub fn with_auth(auth: DeepgramAuth) -> Self {
        Self {
            auth,
            model: DEFAULT_MODEL.into(),
            language: None,
            keyterms: Vec::new(),
            diarize: true,
            url: DEFAULT_URL.into(),
            reconnect_backoff: DEFAULT_RECONNECT_BACKOFF_MS
                .iter()
                .map(|&ms| Duration::from_millis(ms))
                .collect(),
        }
    }

    /// The streaming URL with every query parameter set.
    pub fn listen_url(&self, diarize: bool) -> Result<Url, SttError> {
        let mut url = Url::parse(&self.url).map_err(|e| SttError::NotConfigured(e.to_string()))?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("model", &self.model)
                .append_pair("encoding", "linear16")
                .append_pair("sample_rate", &SAMPLE_RATE_HZ.to_string())
                .append_pair("channels", "1")
                .append_pair("interim_results", "true")
                .append_pair("smart_format", "true")
                .append_pair("punctuate", "true")
                .append_pair("utterance_end_ms", "1000")
                // Always on: without it Deepgram keeps the audio to train its
                // models. With it, nothing is kept once the reply is sent.
                .append_pair("mip_opt_out", "true");
            if let Some(lang) = &self.language {
                q.append_pair("language", lang);
                if lang == "multi" {
                    // Cut at shorter pauses, where speakers switch language.
                    q.append_pair("endpointing", "100");
                }
            }
            if diarize {
                q.append_pair("diarize_model", "latest");
            }
            for term in &self.keyterms {
                q.append_pair("keyterm", term);
            }
        }
        Ok(url)
    }
}

pub struct DeepgramProvider {
    config: DeepgramConfig,
}

impl DeepgramProvider {
    pub fn new(config: DeepgramConfig) -> Self {
        // rustls needs one process-wide crypto provider; keep whichever is
        // already installed (e.g. by the app), otherwise use aws-lc-rs.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        Self { config }
    }
}

#[async_trait]
impl SttProvider for DeepgramProvider {
    async fn start_stream(
        &self,
        channel: Channel,
    ) -> Result<(AudioSender, EventReceiver), SttError> {
        if let DeepgramAuth::ApiKey(key) = &self.config.auth
            && key.trim().is_empty()
        {
            return Err(SttError::NotConfigured(
                "Deepgram API key is missing".into(),
            ));
        }
        // Speaker labels only make sense for the other side of the call.
        let diarize = self.config.diarize && channel == Channel::System;
        let url = self.config.listen_url(diarize)?;
        let (audio_tx, audio_rx) = mpsc::channel::<Vec<i16>>(256);
        let (event_tx, event_rx) = mpsc::channel(256);
        let session = Session {
            url,
            auth: self.config.auth.clone(),
            force_refresh: false,
            channel,
            audio_rx,
            event_tx,
            replay: ReplayBuffer::default(),
            healthy: false,
            backoff: self.config.reconnect_backoff.clone(),
            audio_closed: false,
        };
        let crash_tx = session.event_tx.clone();
        let task = tokio::spawn(session.run());
        // A panic in the session must surface as an error, not a silent end.
        tokio::spawn(async move {
            if let Err(e) = task.await
                && e.is_panic()
            {
                let _ = crash_tx
                    .send(Err(SttError::Provider("Deepgram session crashed".into())))
                    .await;
            }
        });
        Ok((audio_tx, event_rx))
    }
}

/// Audio sent but not yet covered by a final result, for replay on reconnect.
#[derive(Debug, Default)]
struct ReplayBuffer {
    samples: VecDeque<i16>,
    /// Stream position (in samples) of `samples[0]`.
    start: u64,
}

impl ReplayBuffer {
    fn push(&mut self, chunk: &[i16]) {
        self.samples.extend(chunk);
        let excess = self.samples.len().saturating_sub(MAX_REPLAY_SAMPLES);
        if excess > 0 {
            self.samples.drain(..excess);
            self.start += excess as u64;
        }
    }

    /// Drops audio before `position` (in samples): it has a final transcript.
    fn confirm_until(&mut self, position: u64) {
        if position <= self.start {
            return;
        }
        let n = ((position - self.start) as usize).min(self.samples.len());
        self.samples.drain(..n);
        self.start += n as u64;
    }

    fn start_ms(&self) -> u64 {
        self.start * 1000 / SAMPLE_RATE_HZ as u64
    }
}

enum Ended {
    /// The audio sender was dropped and the stream finished cleanly.
    Done,
    /// The connection dropped; try again.
    Dropped(String),
    /// Unrecoverable (bad key, bad request).
    Fatal(SttError),
    /// Deepgram rejected a server-issued token (e.g. it expired): fetch a
    /// fresh one and retry once before giving up.
    TokenRejected,
}

struct Session {
    url: Url,
    auth: DeepgramAuth,
    /// Skip the cached token on the next connection.
    force_refresh: bool,
    channel: Channel,
    audio_rx: mpsc::Receiver<Vec<i16>>,
    event_tx: mpsc::Sender<Result<SttEvent, SttError>>,
    replay: ReplayBuffer,
    /// Set once the current connection has delivered a `Results` message.
    /// Only a connection that got that far counts as recovered.
    healthy: bool,
    backoff: Vec<Duration>,
    /// The caller dropped the audio sender: no more audio will arrive.
    audio_closed: bool,
}

impl Session {
    async fn run(mut self) {
        // Consecutive failed connections; reset by any connection that worked.
        let mut failures = 0usize;
        let mut token_rejected = false;
        loop {
            let ended = self.connection().await;
            if std::mem::take(&mut self.healthy) {
                failures = 0;
                token_rejected = false;
            }
            match ended {
                Ended::Done => return,
                Ended::TokenRejected if !token_rejected => {
                    token_rejected = true;
                    self.force_refresh = true;
                    continue;
                }
                Ended::TokenRejected => {
                    let _ = self
                        .event_tx
                        .send(Err(SttError::NotConfigured(
                            "Deepgram rejected a fresh token from the Porridge server".into(),
                        )))
                        .await;
                    return;
                }
                Ended::Fatal(err) => {
                    let _ = self.event_tx.send(Err(err)).await;
                    return;
                }
                Ended::Dropped(reason) => {
                    let Some(&backoff) = self.backoff.get(failures) else {
                        let _ = self
                            .event_tx
                            .send(Err(SttError::Connection(format!(
                                "gave up after {failures} reconnects: {reason}"
                            ))))
                            .await;
                        return;
                    };
                    failures += 1;
                    tracing::warn!(channel = ?self.channel, %reason, ?backoff, "deepgram reconnecting");
                    // Keep taking audio while waiting, so capture never blocks.
                    let until = Instant::now() + backoff;
                    while !self.audio_closed {
                        tokio::select! {
                            _ = sleep_until(until) => break,
                            chunk = self.audio_rx.recv() => match chunk {
                                Some(chunk) => self.replay.push(&chunk),
                                None => self.audio_closed = true,
                            },
                        }
                    }
                    if self.audio_closed {
                        // Nothing left to transcribe: done, no reconnect needed.
                        if self.replay.samples.is_empty() {
                            return;
                        }
                        sleep_until(until).await;
                    }
                }
            }
        }
    }

    /// Runs one WebSocket connection until it ends.
    async fn connection(&mut self) -> Ended {
        let mut request = match self.url.as_str().into_client_request() {
            Ok(r) => r,
            Err(e) => return Ended::Fatal(SttError::NotConfigured(e.to_string())),
        };
        let header = match &self.auth {
            DeepgramAuth::ApiKey(key) => format!("Token {key}"),
            DeepgramAuth::Tokens(source) => {
                match source.token(std::mem::take(&mut self.force_refresh)).await {
                    Ok(token) => format!("Bearer {token}"),
                    // Server unreachable: retry like any dropped connection.
                    Err(SttError::Connection(e)) => return Ended::Dropped(e),
                    Err(e) => return Ended::Fatal(e),
                }
            }
        };
        let auth = match HeaderValue::from_str(&header) {
            Ok(v) => v,
            Err(_) => {
                return Ended::Fatal(SttError::NotConfigured(
                    "credential has invalid characters".into(),
                ));
            }
        };
        request.headers_mut().insert("Authorization", auth);
        let using_tokens = matches!(self.auth, DeepgramAuth::Tokens(_));

        let ws = match tokio_tungstenite::connect_async(request).await {
            Ok((ws, _)) => ws,
            Err(tungstenite::Error::Http(resp)) => {
                let status = resp.status();
                return if using_tokens && status == 401 {
                    Ended::TokenRejected
                } else if status == 401 || status == 403 {
                    Ended::Fatal(SttError::NotConfigured(format!(
                        "Deepgram rejected the API key ({status})"
                    )))
                } else if status.is_client_error() {
                    Ended::Fatal(SttError::Provider(format!(
                        "Deepgram refused the stream ({status})"
                    )))
                } else {
                    Ended::Dropped(format!("handshake failed ({status})"))
                };
            }
            Err(e) => return Ended::Dropped(e.to_string()),
        };
        let (mut sink, mut stream) = ws.split();

        // Timestamps from this connection start at the oldest unconfirmed audio.
        let offset_samples = self.replay.start;
        let offset_ms = self.replay.start_ms();
        if !self.replay.samples.is_empty() {
            let backlog: Vec<i16> = self.replay.samples.iter().copied().collect();
            if let Err(e) = sink.send(Message::Binary(pcm_bytes(&backlog).into())).await {
                return Ended::Dropped(e.to_string());
            }
        }

        let mut audio_open = !self.audio_closed;
        if !audio_open
            && let Err(e) = sink
                .send(Message::Text(r#"{"type":"CloseStream"}"#.into()))
                .await
        {
            return Ended::Dropped(e.to_string());
        }
        let mut keepalive = Instant::now() + KEEPALIVE_EVERY;
        loop {
            tokio::select! {
                chunk = self.audio_rx.recv(), if audio_open => match chunk {
                    Some(chunk) => {
                        self.replay.push(&chunk);
                        keepalive = Instant::now() + KEEPALIVE_EVERY;
                        if let Err(e) = sink.send(Message::Binary(pcm_bytes(&chunk).into())).await {
                            return Ended::Dropped(e.to_string());
                        }
                    }
                    None => {
                        // Flush: Deepgram sends the last finals, then closes.
                        audio_open = false;
                        self.audio_closed = true;
                        if let Err(e) = sink.send(Message::Text(r#"{"type":"CloseStream"}"#.into())).await {
                            return Ended::Dropped(e.to_string());
                        }
                    }
                },
                _ = sleep_until(keepalive), if audio_open => {
                    keepalive = Instant::now() + KEEPALIVE_EVERY;
                    if let Err(e) = sink.send(Message::Text(r#"{"type":"KeepAlive"}"#.into())).await {
                        return Ended::Dropped(e.to_string());
                    }
                }
                msg = stream.next() => match msg {
                    Some(Ok(Message::Text(text))) => match parse_message(&text, self.channel, offset_ms) {
                        Parsed::Events { events, final_end_ms } => {
                            self.healthy = true;
                            if let Some(end_ms) = final_end_ms {
                                let end_in_conn = end_ms.saturating_sub(offset_ms);
                                self.replay.confirm_until(offset_samples + end_in_conn * SAMPLE_RATE_HZ as u64 / 1000);
                            }
                            for event in events {
                                if self.event_tx.send(Ok(event)).await.is_err() {
                                    return Ended::Done; // nobody is listening any more
                                }
                            }
                        }
                        Parsed::Error(message) => return Ended::Fatal(SttError::Provider(message)),
                        Parsed::Ignore => {}
                    },
                    // After CloseStream, Deepgram sends the last finals and a close frame.
                    Some(Ok(Message::Close(_))) if !audio_open => return Ended::Done,
                    Some(Ok(Message::Close(frame))) => {
                        return Ended::Dropped(
                            frame.map(|f| f.reason.to_string()).unwrap_or_else(|| "closed".into()),
                        );
                    }
                    Some(Ok(_)) => {}
                    // An abrupt end, even while flushing, may lose the last finals:
                    // reconnect and replay unless everything is already confirmed.
                    Some(Err(_)) | None if !audio_open && self.replay.samples.is_empty() => return Ended::Done,
                    Some(Err(e)) => return Ended::Dropped(e.to_string()),
                    None => return Ended::Dropped("stream ended".into()),
                },
            }
        }
    }
}

fn pcm_bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

#[derive(Debug, PartialEq)]
enum Parsed {
    Events {
        events: Vec<SttEvent>,
        /// For final results: where the result ends on the stream timeline.
        final_end_ms: Option<u64>,
    },
    Error(String),
    Ignore,
}

/// Turns one Deepgram message into transcript events, one per speaker run.
fn parse_message(text: &str, channel: Channel, offset_ms: u64) -> Parsed {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Parsed::Ignore;
    };
    match v["type"].as_str() {
        Some("Results") => {}
        Some("Error") => {
            let msg = v["description"]
                .as_str()
                .or(v["message"].as_str())
                .unwrap_or("unknown error");
            return Parsed::Error(msg.to_string());
        }
        _ => return Parsed::Ignore,
    }

    let is_final = v["is_final"].as_bool().unwrap_or(false);
    let secs_to_ms = |s: f64| offset_ms + (s * 1000.0).round() as u64;
    let result_start = v["start"].as_f64().unwrap_or(0.0);
    let result_end = result_start + v["duration"].as_f64().unwrap_or(0.0);
    let final_end_ms = is_final.then(|| secs_to_ms(result_end));

    let alt = &v["channel"]["alternatives"][0];
    let transcript = alt["transcript"].as_str().unwrap_or("").trim();
    if transcript.is_empty() {
        return Parsed::Events {
            events: Vec::new(),
            final_end_ms,
        };
    }

    let words = alt["words"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut events: Vec<SttEvent> = Vec::new();
    for w in words {
        let text = w["punctuated_word"]
            .as_str()
            .or(w["word"].as_str())
            .unwrap_or("");
        let speaker = w["speaker"]
            .as_u64()
            .map(|s| speaker_label(&format!("speaker_{s}"), offset_ms));
        let start = secs_to_ms(w["start"].as_f64().unwrap_or(result_start));
        let end = secs_to_ms(w["end"].as_f64().unwrap_or(result_end));
        match events.last_mut() {
            Some(run) if run.speaker == speaker => {
                run.text.push(' ');
                run.text.push_str(text);
                run.end_ms = end;
            }
            _ => events.push(SttEvent {
                channel,
                speaker,
                start_ms: start,
                end_ms: end,
                text: text.to_string(),
                is_final,
            }),
        }
    }
    if events.is_empty() {
        events.push(SttEvent {
            channel,
            speaker: None,
            start_ms: secs_to_ms(result_start),
            end_ms: secs_to_ms(result_end),
            text: transcript.to_string(),
            is_final,
        });
    }
    Parsed::Events {
        events,
        final_end_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn results(is_final: bool, start: f64, words: &str) -> String {
        format!(
            r#"{{"type":"Results","is_final":{is_final},"speech_final":{is_final},"start":{start},"duration":2.0,
               "channel":{{"alternatives":[{{"transcript":"x","words":[{words}]}}]}}}}"#
        )
    }

    #[test]
    fn url_has_expected_params() {
        let mut cfg = DeepgramConfig::new("k");
        cfg.keyterms = vec!["Porridge".into(), "Acme".into()];
        cfg.language = Some("en".into());
        let url = cfg.listen_url(true).unwrap();
        let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let has = |k: &str, v: &str| q.iter().any(|(a, b)| a == k && b == v);
        assert!(has("model", "nova-3"));
        assert!(has("encoding", "linear16"));
        assert!(has("sample_rate", "16000"));
        assert!(has("interim_results", "true"));
        assert!(has("diarize_model", "latest"));
        assert!(has("keyterm", "Porridge") && has("keyterm", "Acme"));
        assert!(has("language", "en"));
        assert!(!url.query_pairs().any(|(k, _)| k == "endpointing"));
        cfg.language = Some("multi".into());
        let any = cfg.listen_url(true).unwrap();
        let has_any = |k: &str, v: &str| any.query_pairs().any(|p| p == (k.into(), v.into()));
        assert!(has_any("language", "multi") && has_any("endpointing", "100"));
        assert!(has_any("diarize_model", "latest"), "with speaker labels");
        let no_diarize = cfg.listen_url(false).unwrap();
        assert!(!no_diarize.query_pairs().any(|(k, _)| k == "diarize_model"));
    }

    #[test]
    fn deepgram_is_always_told_not_to_keep_the_audio() {
        for language in [None, Some("en"), Some("multi")] {
            for diarize in [true, false] {
                let mut cfg = DeepgramConfig::new("k");
                cfg.language = language.map(Into::into);
                let url = cfg.listen_url(diarize).unwrap();
                let opt_out: Vec<_> = url
                    .query_pairs()
                    .filter(|(k, _)| k == "mip_opt_out")
                    .map(|(_, v)| v.into_owned())
                    .collect();
                assert_eq!(opt_out, ["true"], "{language:?}, diarize {diarize}");
            }
        }
    }

    #[test]
    fn splits_final_result_into_speaker_runs() {
        let words = r#"{"word":"hi","punctuated_word":"Hi,","start":0.1,"end":0.3,"speaker":0},
                       {"word":"all","punctuated_word":"all.","start":0.3,"end":0.6,"speaker":0},
                       {"word":"hello","punctuated_word":"Hello!","start":1.0,"end":1.4,"speaker":1}"#;
        let Parsed::Events {
            events,
            final_end_ms,
        } = parse_message(&results(true, 0.0, words), Channel::System, 5_000)
        else {
            panic!("expected events");
        };
        assert_eq!(final_end_ms, Some(7_000));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].text, "Hi, all.");
        // Numbers start over on a reconnect (here at 5 s), so labels say which.
        assert_eq!(events[0].speaker.as_deref(), Some("speaker_0@5000"));
        assert_eq!((events[0].start_ms, events[0].end_ms), (5_100, 5_600));
        assert_eq!(events[1].text, "Hello!");
        assert_eq!(events[1].speaker.as_deref(), Some("speaker_1@5000"));
        assert!(
            events
                .iter()
                .all(|e| e.is_final && e.channel == Channel::System)
        );
    }

    #[test]
    fn interim_without_speakers_is_one_event() {
        let words = r#"{"word":"so","punctuated_word":"So","start":0.0,"end":0.2},
                       {"word":"yeah","punctuated_word":"yeah","start":0.2,"end":0.5}"#;
        let Parsed::Events {
            events,
            final_end_ms,
        } = parse_message(&results(false, 1.0, words), Channel::Mic, 0)
        else {
            panic!("expected events");
        };
        assert_eq!(final_end_ms, None);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text, "So yeah");
        assert!(!events[0].is_final);
    }

    #[test]
    fn empty_final_still_confirms_audio() {
        let msg = r#"{"type":"Results","is_final":true,"start":3.0,"duration":1.5,"channel":{"alternatives":[{"transcript":"","words":[]}]}}"#;
        assert_eq!(
            parse_message(msg, Channel::Mic, 0),
            Parsed::Events {
                events: vec![],
                final_end_ms: Some(4_500)
            }
        );
    }

    #[test]
    fn errors_and_other_messages() {
        let err = r#"{"type":"Error","description":"bad things"}"#;
        assert_eq!(
            parse_message(err, Channel::Mic, 0),
            Parsed::Error("bad things".into())
        );
        assert_eq!(
            parse_message(r#"{"type":"Metadata"}"#, Channel::Mic, 0),
            Parsed::Ignore
        );
        assert_eq!(parse_message("not json", Channel::Mic, 0), Parsed::Ignore);
    }

    #[test]
    fn replay_buffer_trims_confirmed_and_caps_size() {
        let mut buf = ReplayBuffer::default();
        buf.push(&[1; 16_000]); // 1 s
        buf.confirm_until(8_000);
        assert_eq!((buf.start, buf.samples.len()), (8_000, 8_000));
        assert_eq!(buf.start_ms(), 500);
        buf.confirm_until(4_000); // behind the start: no-op
        assert_eq!(buf.start, 8_000);
        buf.confirm_until(1_000_000); // past the end: clamps
        assert!(buf.samples.is_empty());
        buf.push(&vec![0; MAX_REPLAY_SAMPLES + 10]);
        assert_eq!(buf.samples.len(), MAX_REPLAY_SAMPLES);
    }

    #[test]
    fn pcm_is_little_endian() {
        assert_eq!(pcm_bytes(&[1, -2]), vec![1, 0, 0xFE, 0xFF]);
    }

    #[tokio::test]
    async fn missing_key_is_rejected_up_front() {
        let provider = DeepgramProvider::new(DeepgramConfig::new("  "));
        assert!(matches!(
            provider.start_stream(Channel::Mic).await,
            Err(SttError::NotConfigured(_))
        ));
    }
}
