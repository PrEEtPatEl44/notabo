//! Audio capture for Porridge: the user's mic ("Me") and, separately, the
//! call's audio ("Them"). Every source delivers 16 kHz mono 16-bit PCM in
//! 100 ms chunks on a tokio channel, the format `porridge-stt` streams.
//!
//! Sources:
//! - [`file::start`] plays a WAV file as if it were a mic (tests, demos,
//!   end-to-end runs without a microphone or permission prompt).
//! - [`mic::start`] captures the default input device and follows it when it
//!   changes mid-call (AirPods connecting, a new default mic).
//! - `system::start` (macOS) captures everything the Mac plays, i.e. the
//!   other people on the call, with a Core Audio process tap.
//!
//! Nothing here writes audio to disk; keeping recordings is opt-in and
//! handled by the caller.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use tokio::sync::mpsc;

pub mod archive;
pub mod file;
pub mod mic;
pub mod resample;
#[cfg(target_os = "macos")]
pub mod system;

/// Output sample rate for every source.
pub const SAMPLE_RATE: u32 = 16_000;
/// Samples per chunk: 100 ms at 16 kHz.
pub const CHUNK_SAMPLES: usize = 1_600;

/// 16 kHz mono PCM.
pub type Chunk = Vec<i16>;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("no microphone found")]
    NoInputDevice,
    #[error("audio device error: {0}")]
    Device(String),
    #[error("audio file error: {0}")]
    File(String),
    #[error("{0}")]
    PermissionNeeded(String),
}

/// A running capture. Receive chunks from `chunks`; drop it (or call
/// [`Capture::stop`]) to stop. The channel closes when the source ends.
pub struct Capture {
    pub chunks: mpsc::Receiver<Chunk>,
    stop: Arc<AtomicBool>,
    device: Arc<Mutex<String>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    fn new(
        chunks: mpsc::Receiver<Chunk>,
        stop: Arc<AtomicBool>,
        device: Arc<Mutex<String>>,
        thread: JoinHandle<()>,
    ) -> Self {
        Self {
            chunks,
            stop,
            device,
            thread: Some(thread),
        }
    }

    /// The device (or file) currently being captured.
    pub fn device_name(&self) -> String {
        self.device.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// Stops capturing and waits for the capture thread to finish.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Turns interleaved frames at any rate and channel count into 16 kHz mono
/// chunks of exactly [`CHUNK_SAMPLES`].
pub struct Pipeline {
    channels: usize,
    resampler: resample::Resampler,
    pending: Vec<i16>,
}

impl Pipeline {
    pub fn new(input_rate: u32, channels: u16) -> Self {
        Self {
            channels: channels.max(1) as usize,
            resampler: resample::Resampler::new(input_rate, SAMPLE_RATE),
            pending: Vec::with_capacity(CHUNK_SAMPLES * 2),
        }
    }

    pub fn input_rate(&self) -> u32 {
        self.resampler.input_rate()
    }

    /// Feeds interleaved `f32` frames in -1.0..=1.0; returns any full chunks.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<Chunk> {
        let mono: Vec<f32> = if self.channels == 1 {
            interleaved.to_vec()
        } else {
            interleaved
                .chunks_exact(self.channels)
                .map(|f| f.iter().sum::<f32>() / self.channels as f32)
                .collect()
        };
        let resampled = self.resampler.process(&mono);
        self.pending.extend(resampled.iter().map(|&s| to_i16(s)));
        self.drain_full()
    }

    /// Returns what's left as a final, possibly short, chunk.
    pub fn flush(&mut self) -> Option<Chunk> {
        (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending))
    }

    /// Carries unsent samples over to a pipeline for a new device.
    pub fn continue_with(self, input_rate: u32, channels: u16) -> Self {
        let mut next = Self::new(input_rate, channels);
        next.pending = self.pending;
        next
    }

    fn drain_full(&mut self) -> Vec<Chunk> {
        let mut out = Vec::new();
        while self.pending.len() >= CHUNK_SAMPLES {
            out.push(self.pending.drain(..CHUNK_SAMPLES).collect());
        }
        out
    }
}

fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

/// Watches a mic for the sign of a denied permission: macOS delivers exact
/// digital silence instead of an error. A real mic always has some noise.
#[derive(Debug, Default)]
pub struct SilenceWatch {
    zero_samples: usize,
}

impl SilenceWatch {
    /// Seconds of exact zeros after which the mic is probably blocked.
    pub const LIMIT_SECS: usize = 3;

    /// Feeds a chunk; returns true once the limit of exact zeros is reached
    /// (and keeps returning true until a non-zero sample arrives).
    pub fn push(&mut self, chunk: &[i16]) -> bool {
        if chunk.iter().all(|&s| s == 0) {
            self.zero_samples += chunk.len();
        } else {
            self.zero_samples = 0;
        }
        self.zero_samples >= Self::LIMIT_SECS * SAMPLE_RATE as usize
    }
}

/// Root-mean-square level of a chunk in dBFS (silence is -inf).
pub fn level_dbfs(chunk: &[i16]) -> f32 {
    if chunk.is_empty() {
        return f32::NEG_INFINITY;
    }
    let mean_sq = chunk
        .iter()
        .map(|&s| {
            let x = s as f64 / i16::MAX as f64;
            x * x
        })
        .sum::<f64>()
        / chunk.len() as f64;
    (10.0 * mean_sq.log10()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_downmixes_resamples_and_chunks() {
        // One second of 48 kHz stereo: left = 0.5, right = -0.5 → mono 0.
        let mut p = Pipeline::new(48_000, 2);
        let frames: Vec<f32> = (0..48_000).flat_map(|_| [0.5, -0.5]).collect();
        let chunks = p.push(&frames);
        let total: usize =
            chunks.iter().map(Vec::len).sum::<usize>() + p.flush().map(|c| c.len()).unwrap_or(0);
        assert!((15_900..=16_000).contains(&total), "{total}");
        assert!(chunks.iter().all(|c| c.len() == CHUNK_SAMPLES));
        assert!(chunks.iter().flatten().all(|&s| s == 0));
    }

    #[test]
    fn continuing_keeps_unsent_samples() {
        let mut p = Pipeline::new(16_000, 1);
        assert!(p.push(&[0.25; 1_000]).is_empty());
        let mut p = p.continue_with(16_000, 1);
        let chunks = p.push(&[0.25; 600]);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].len(), CHUNK_SAMPLES);
    }

    #[test]
    fn exact_silence_means_the_mic_is_probably_blocked() {
        let mut w = SilenceWatch::default();
        let zeros = vec![0i16; CHUNK_SAMPLES];
        for _ in 0..29 {
            assert!(!w.push(&zeros));
        }
        assert!(w.push(&zeros), "3 s of zeros");
        let mut quiet_room = vec![0i16; CHUNK_SAMPLES];
        quiet_room[7] = 2;
        assert!(!w.push(&quiet_room), "any noise resets it");
    }

    #[test]
    fn level_of_full_scale_and_silence() {
        assert!((level_dbfs(&[i16::MAX; 100]) - 0.0).abs() < 0.01);
        assert_eq!(level_dbfs(&[0; 100]), f32::NEG_INFINITY);
    }
}
