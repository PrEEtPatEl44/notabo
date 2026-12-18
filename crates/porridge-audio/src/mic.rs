//! The default microphone, followed across device changes.
//!
//! A supervisor thread owns the cpal stream (it isn't `Send` on every
//! platform). It rebuilds the stream when the stream reports an error or the
//! system's default input changes, so plugging in AirPods mid-call switches
//! to them without stopping the capture. Samples are converted off the audio
//! callback, which only copies into a channel.
//!
//! On macOS the first capture triggers the Microphone permission prompt. If
//! permission is denied, macOS delivers silence rather than an error.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use tokio::sync::mpsc;

use crate::{AudioError, Capture, Chunk, Pipeline};

/// How often to check whether the default input device changed.
const DEVICE_POLL: Duration = Duration::from_secs(1);

/// Starts capturing the default microphone.
pub fn start() -> Result<Capture, AudioError> {
    // Fail fast if there's no input at all; later changes are handled.
    let host = cpal::default_host();
    host.default_input_device()
        .ok_or(AudioError::NoInputDevice)?;

    let (tx, rx) = mpsc::channel::<Chunk>(256);
    let stop = Arc::new(AtomicBool::new(false));
    let device_name = Arc::new(Mutex::new(String::new()));
    let (stop_flag, name) = (stop.clone(), device_name.clone());
    let thread = std::thread::Builder::new()
        .name("porridge-audio-mic".into())
        .spawn(move || supervise(tx, stop_flag, name))
        .map_err(|e| AudioError::Device(e.to_string()))?;
    Ok(Capture::new(rx, stop, device_name, thread))
}

fn device_id(device: &cpal::Device) -> String {
    device.id().map(|id| id.to_string()).unwrap_or_default()
}

fn device_label(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| device_id(device))
}

fn supervise(tx: mpsc::Sender<Chunk>, stop: Arc<AtomicBool>, name: Arc<Mutex<String>>) {
    let host = cpal::default_host();
    let mut pipeline: Option<Pipeline> = None;

    while !stop.load(Ordering::Relaxed) && !tx.is_closed() {
        let Some(device) = host.default_input_device() else {
            std::thread::sleep(DEVICE_POLL);
            continue;
        };
        let id = device_id(&device);
        let (frames_tx, frames_rx) = std_mpsc::sync_channel::<Vec<f32>>(512);
        let failed = Arc::new(AtomicBool::new(false));
        let (stream, rate, channels) = match open(&device, frames_tx, failed.clone()) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "could not open the microphone; retrying");
                std::thread::sleep(DEVICE_POLL);
                continue;
            }
        };
        if let Ok(mut n) = name.lock() {
            *n = device_label(&device);
        }
        tracing::info!(device = %device_label(&device), rate, channels, "microphone started");
        let mut p = match pipeline.take() {
            Some(prev) => prev.continue_with(rate, channels),
            None => Pipeline::new(rate, channels),
        };

        let mut last_check = Instant::now();
        loop {
            match frames_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(frames) => {
                    for chunk in p.push(&frames) {
                        if tx.blocking_send(chunk).is_err() {
                            return;
                        }
                    }
                }
                Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if stop.load(Ordering::Relaxed) {
                drop(stream);
                if let Some(rest) = p.flush() {
                    let _ = tx.blocking_send(rest);
                }
                return;
            }
            if failed.load(Ordering::Relaxed) {
                tracing::info!("microphone stream ended; reopening");
                break;
            }
            if last_check.elapsed() >= DEVICE_POLL {
                last_check = Instant::now();
                let now = host.default_input_device().map(|d| device_id(&d));
                if now.as_deref() != Some(id.as_str()) {
                    tracing::info!("default microphone changed; switching");
                    break;
                }
            }
        }
        drop(stream);
        pipeline = Some(p);
    }
}

type Opened = (cpal::Stream, u32, u16);

fn open(
    device: &cpal::Device,
    frames: std_mpsc::SyncSender<Vec<f32>>,
    failed: Arc<AtomicBool>,
) -> Result<Opened, String> {
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let rate = config.sample_rate();
    let channels = config.channels();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(device, &config.into(), frames, failed),
        cpal::SampleFormat::I16 => build::<i16>(device, &config.into(), frames, failed),
        cpal::SampleFormat::I32 => build::<i32>(device, &config.into(), frames, failed),
        cpal::SampleFormat::U16 => build::<u16>(device, &config.into(), frames, failed),
        cpal::SampleFormat::U8 => build::<u8>(device, &config.into(), frames, failed),
        cpal::SampleFormat::F64 => build::<f64>(device, &config.into(), frames, failed),
        other => return Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate, channels))
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    frames: std_mpsc::SyncSender<Vec<f32>>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            *config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let converted: Vec<f32> = data.iter().map(|s| s.to_sample::<f32>()).collect();
                // Never block the audio thread; if the consumer is behind, drop.
                let _ = frames.try_send(converted);
            },
            move |err| {
                tracing::warn!(error = %err, "microphone stream error");
                failed.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())
}
