//! Live check of a capture source: prints the device and the level once a
//! second, and optionally saves what it heard.
//!
//!   cargo run -p porridge-audio --example record -- --seconds 10 [--out me.wav] [--file in.wav | --system]

use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let seconds: u64 = arg("--seconds").and_then(|s| s.parse().ok()).unwrap_or(5);
    let out = arg("--out");
    let file = arg("--file");
    let system = args.iter().any(|a| a == "--system");
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async move {
        let mut cap = match file {
            Some(f) => porridge_audio::file::start(f, true),
            #[cfg(target_os = "macos")]
            None if system => porridge_audio::system::start(),
            None => porridge_audio::mic::start(),
        }
        .unwrap_or_else(|e| panic!("could not start capture: {e}"));
        let mut all = Vec::new();
        let mut second = Vec::new();
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut announced = String::new();
        while Instant::now() < end {
            let wait = end.saturating_duration_since(Instant::now());
            let Ok(Some(chunk)) = tokio::time::timeout(wait, cap.chunks.recv()).await else {
                break;
            };
            let device = cap.device_name();
            if device != announced {
                println!("device: {device}");
                announced = device;
            }
            second.extend_from_slice(&chunk);
            all.extend_from_slice(&chunk);
            if second.len() >= porridge_audio::SAMPLE_RATE as usize {
                let db = porridge_audio::level_dbfs(&second);
                let bar = "#".repeat(((db + 60.0).max(0.0) / 2.0) as usize);
                println!("{db:>7.1} dBFS {bar}");
                second.clear();
            }
        }
        cap.stop();
        println!(
            "captured {:.1} s at 16 kHz mono",
            all.len() as f32 / porridge_audio::SAMPLE_RATE as f32
        );
        if let Some(path) = out {
            porridge_audio::file::write(&path, &all).unwrap();
            println!("saved {path}");
        }
    });
}
