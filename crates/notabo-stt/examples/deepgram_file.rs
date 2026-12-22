//! Streams a 16 kHz mono 16-bit WAV file to Deepgram at real-time speed and
//! prints the live transcript.
//!
//! ```sh
//! # DEEPGRAM_API_KEY comes from the environment or a .env file
//! cargo run -p notabo-stt --example deepgram_file -- path/to/audio.wav [--fast] [--them] [--language=multi]
//! ```
//! `--fast` sends audio 4x faster than real time. `--them` treats the file as
//! the system channel, which turns on speaker labels.
//!
//! With `NOTABO_SERVER_URL` and `NOTABO_DEVICE_TOKEN` set, the example
//! gets short-lived tokens from notabo-server instead of using a key.

use std::time::Duration;

use notabo_core::Channel;
use notabo_stt::token::ServerTokenSource;
use notabo_stt::{
    SttProvider,
    deepgram::{DeepgramConfig, DeepgramProvider},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .ok_or("usage: deepgram_file <file.wav> [--fast] [--them]")?;
    let fast = args.iter().any(|a| a == "--fast");
    let channel = if args.iter().any(|a| a == "--them") {
        Channel::System
    } else {
        Channel::Mic
    };

    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    if spec.sample_rate != 16_000 || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(format!("need 16 kHz mono 16-bit WAV, got {spec:?}").into());
    }
    let samples: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>()?;

    let mut config =
        match (
            std::env::var("NOTABO_SERVER_URL"),
            std::env::var("NOTABO_DEVICE_TOKEN"),
        ) {
            (Ok(server), Ok(device)) => {
                eprintln!("using short-lived tokens from {server}");
                DeepgramConfig::with_token_source(std::sync::Arc::new(ServerTokenSource::deepgram(
                    &server, device,
                )))
            }
            _ => DeepgramConfig::new(std::env::var("DEEPGRAM_API_KEY").map_err(
                |_| "set DEEPGRAM_API_KEY, or NOTABO_SERVER_URL and NOTABO_DEVICE_TOKEN",
            )?),
        };
    config.language = args
        .iter()
        .find_map(|a| a.strip_prefix("--language="))
        .map(str::to_string);
    let provider = DeepgramProvider::new(config);
    let (audio_tx, mut events) = provider.start_stream(channel).await?;

    let chunk = 1_600; // 100 ms
    let pace = Duration::from_millis(if fast { 25 } else { 100 });
    let sender = tokio::spawn(async move {
        for part in samples.chunks(chunk) {
            if audio_tx.send(part.to_vec()).await.is_err() {
                break;
            }
            tokio::time::sleep(pace).await;
        }
        // Dropping the sender flushes the stream and ends it.
    });

    let started = std::time::Instant::now();
    let mut finals = 0;
    while let Some(event) = events.recv().await {
        let event = event?;
        let who = event
            .speaker
            .as_deref()
            .unwrap_or(if channel == Channel::Mic {
                "Me"
            } else {
                "Them"
            });
        if event.is_final {
            finals += 1;
            println!("[{:>6} ms] {who}: {}", event.start_ms, event.text);
        } else {
            eprintln!("    … {who}: {}", event.text);
        }
    }
    sender.await?;
    eprintln!(
        "done: {finals} final segments in {:.1} s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
