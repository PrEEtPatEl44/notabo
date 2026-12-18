//! WAV files as an audio source, so recording, transcription and the UI can
//! be exercised end to end without a microphone or a permission prompt.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::{AudioError, CHUNK_SAMPLES, Capture, Chunk, Pipeline, SAMPLE_RATE};

/// Reads any PCM WAV (any rate, channels, 8–32-bit int or float) as 16 kHz mono.
pub fn read(path: impl AsRef<Path>) -> Result<Vec<i16>, AudioError> {
    let mut reader =
        hound::WavReader::open(path.as_ref()).map_err(|e| AudioError::File(e.to_string()))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| AudioError::File(e.to_string()))?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<_, _>>()
                .map_err(|e| AudioError::File(e.to_string()))?
        }
    };
    let mut pipeline = Pipeline::new(spec.sample_rate, spec.channels);
    let mut out: Vec<i16> = pipeline.push(&samples).into_iter().flatten().collect();
    out.extend(pipeline.flush().unwrap_or_default());
    Ok(out)
}

/// Writes 16 kHz mono PCM as a WAV file.
pub fn write(path: impl AsRef<Path>, samples: &[i16]) -> Result<(), AudioError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w =
        hound::WavWriter::create(path, spec).map_err(|e| AudioError::File(e.to_string()))?;
    for &s in samples {
        w.write_sample(s)
            .map_err(|e| AudioError::File(e.to_string()))?;
    }
    w.finalize().map_err(|e| AudioError::File(e.to_string()))
}

/// Plays a WAV file as a capture: 100 ms chunks, in real time when
/// `realtime` (like a mic), or as fast as the receiver takes them.
/// The channel closes after the last chunk.
pub fn start(path: impl AsRef<Path>, realtime: bool) -> Result<Capture, AudioError> {
    let samples = read(path.as_ref())?;
    let name = path
        .as_ref()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (tx, rx) = mpsc::channel::<Chunk>(64);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("porridge-audio-file".into())
        .spawn(move || {
            let started = Instant::now();
            for (i, chunk) in samples.chunks(CHUNK_SAMPLES).enumerate() {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                if realtime {
                    let due = started + Duration::from_millis(100 * i as u64);
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                }
                if tx.blocking_send(chunk.to_vec()).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| AudioError::Device(e.to_string()))?;
    Ok(Capture::new(rx, stop, Arc::new(Mutex::new(name)), thread))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone_wav(path: &Path, rate: u32, channels: u16, secs: f32) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..(rate as f32 * secs) as usize {
            let s = 0.3 * (2.0 * std::f32::consts::PI * 500.0 * i as f32 / rate as f32).sin();
            for _ in 0..channels {
                w.write_sample(s).unwrap();
            }
        }
        w.finalize().unwrap();
    }

    #[test]
    fn reads_any_format_as_16k_mono() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo48k.wav");
        tone_wav(&path, 48_000, 2, 1.0);
        let pcm = read(&path).unwrap();
        assert!((15_900..=16_000).contains(&pcm.len()), "{}", pcm.len());
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((9_000..11_000).contains(&peak), "peak {peak}");

        let out = dir.path().join("out.wav");
        write(&out, &pcm).unwrap();
        assert_eq!(read(&out).unwrap(), pcm, "16 kHz mono round-trips exactly");
    }

    #[tokio::test]
    async fn plays_a_file_as_chunks_then_closes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        tone_wav(&path, 16_000, 1, 0.35);
        let mut cap = start(&path, false).unwrap();
        assert_eq!(cap.device_name(), "tone.wav");
        let mut sizes = Vec::new();
        while let Some(chunk) = cap.chunks.recv().await {
            sizes.push(chunk.len());
        }
        assert_eq!(sizes, vec![1_600, 1_600, 1_600, 800]);
    }

    #[tokio::test]
    async fn realtime_playback_is_paced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        tone_wav(&path, 16_000, 1, 0.5);
        let started = Instant::now();
        let mut cap = start(&path, true).unwrap();
        while cap.chunks.recv().await.is_some() {}
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(380), "{took:?}");
    }

    #[tokio::test]
    async fn dropping_the_capture_stops_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.wav");
        tone_wav(&path, 16_000, 1, 30.0);
        let cap = start(&path, true).unwrap();
        let started = Instant::now();
        drop(cap);
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(matches!(read("/nonexistent.wav"), Err(AudioError::File(_))));
    }
}
