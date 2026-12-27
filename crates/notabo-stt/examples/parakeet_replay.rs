//! Plays recordings (16 kHz mono WAV) to the local model at the speed of a
//! call and writes what came back, and when, as JSON lines.
//!
//!   cargo run --release -p notabo-stt --example parakeet_replay -- \
//!     <helper> <model folder> <mic.wav> <system.wav> <seconds> <out.jsonl>
//!
//! The output holds the transcript: keep it out of the repo.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notabo_core::Channel;
use notabo_stt::SttProvider;
use notabo_stt::parakeet::{ParakeetConfig, ParakeetProvider};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [helper, model, mic, system, seconds, out] = a.as_slice() else {
        panic!("see the top of this file");
    };
    let seconds: usize = seconds.parse().unwrap();
    let provider = ParakeetProvider::new(ParakeetConfig {
        helper: helper.into(),
        model: model.into(),
    })
    .unwrap();
    let out = Arc::new(Mutex::new(std::fs::File::create(out).unwrap()));
    let started = Instant::now();
    let mut tasks = Vec::new();
    for (channel, path) in [(Channel::Mic, mic), (Channel::System, system)] {
        let pcm: Vec<i16> = hound::WavReader::open(path)
            .unwrap()
            .into_samples::<i16>()
            .take(seconds * 16_000)
            .map(Result::unwrap)
            .collect();
        let (audio, mut events) = provider.start_stream(channel).await.unwrap();
        let out = out.clone();
        tasks.push(tokio::spawn(async move {
            while let Some(e) = events.recv().await {
                let at = started.elapsed().as_millis() as u64;
                let line = match e {
                    Ok(e) => serde_json::json!({
                        "at": at, "side": channel, "start": e.start_ms, "end": e.end_ms,
                        "text": e.text, "final": e.is_final,
                    }),
                    Err(e) => {
                        serde_json::json!({"at": at, "side": channel, "error": e.to_string()})
                    }
                };
                writeln!(out.lock().unwrap(), "{line}").unwrap();
            }
        }));
        tasks.push(tokio::spawn(async move {
            for (i, chunk) in pcm.chunks(1_600).enumerate() {
                let due = started + Duration::from_millis(100 * (i as u64 + 1));
                tokio::time::sleep_until(due.into()).await;
                if audio.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
}
