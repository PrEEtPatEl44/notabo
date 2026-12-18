//! The call's audio ("Them"): everything the Mac plays, captured with a Core
//! Audio process tap (macOS 14.2+), so no meeting bot is needed and it works
//! with headphones as well as speakers.
//!
//! Adapted from anarlog's `crates/audio-actual/src/speaker/macos.rs`
//! (Copyright (c) 2023-present Fastrepl, Inc., MIT License; see
//! THIRD_PARTY_NOTICES.md). Simplified: the IO proc copies samples into a
//! channel and a supervisor thread converts them, like the mic source.
//!
//! The first tap asks for the "System Audio Recording" permission. If it's
//! denied, the tap delivers silence.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long to wait for the tap to start. macOS blocks the first start until
/// the user answers the System Audio Recording prompt; if they take longer,
/// the late start is dropped (the receiver is gone) and the user can retry.
const START_TIMEOUT: Duration = Duration::from_secs(15);

use cidre::{av, cat, cf, core_audio as ca, ns, os};
use tokio::sync::mpsc;

use crate::{AudioError, Capture, Chunk, Pipeline};

const TAP_DEVICE_NAME: &str = "Porridge system audio";

struct Ctx {
    format: av::audio::CommonFormat,
    frames: std_mpsc::SyncSender<Vec<f32>>,
}

/// Starts capturing all system output, mixed to mono.
pub fn start() -> Result<Capture, AudioError> {
    let (tx, rx) = mpsc::channel::<Chunk>(256);
    let stop = Arc::new(AtomicBool::new(false));
    let name = Arc::new(Mutex::new(TAP_DEVICE_NAME.to_string()));
    let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(), AudioError>>();
    let stop_flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("porridge-audio-system".into())
        .spawn(move || run(tx, stop_flag, ready_tx))
        .map_err(|e| AudioError::Device(e.to_string()))?;
    match ready_rx.recv_timeout(START_TIMEOUT) {
        Ok(Ok(())) => Ok(Capture::new(rx, stop, name, thread)),
        Ok(Err(e)) => Err(e),
        Err(std_mpsc::RecvTimeoutError::Timeout) => {
            // Don't join: the thread is blocked inside Core Audio. It exits on
            // its own once it starts and finds nobody listening.
            stop.store(true, Ordering::Relaxed);
            Err(AudioError::PermissionNeeded(
                "System audio recording didn't start. Allow Porridge in System Settings > \
                 Privacy & Security > Screen & System Audio Recording, then try again."
                    .into(),
            ))
        }
        Err(std_mpsc::RecvTimeoutError::Disconnected) => {
            Err(AudioError::Device("system audio capture stopped".into()))
        }
    }
}

fn device_err(what: &str, status: impl std::fmt::Debug) -> AudioError {
    AudioError::Device(format!("{what}: {status:?}"))
}

fn run(
    tx: mpsc::Sender<Chunk>,
    stop: Arc<AtomicBool>,
    ready: std_mpsc::Sender<Result<(), AudioError>>,
) {
    // Everything Core Audio-related lives on this thread.
    let (frames_tx, frames_rx) = std_mpsc::sync_channel::<Vec<f32>>(512);
    let (running, rate) = match open(frames_tx) {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // From here on, any return drops `running` in its field order: the device
    // stops before the context its IO proc writes into is freed.
    if ready.send(Ok(())).is_err() || stop.load(Ordering::Relaxed) {
        return;
    }
    tracing::info!(rate, "system audio started");

    let mut pipeline = Pipeline::new(rate, 1);
    loop {
        match frames_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(frames) => {
                for chunk in pipeline.push(&frames) {
                    if tx.blocking_send(chunk).is_err() {
                        return;
                    }
                }
            }
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
            Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if stop.load(Ordering::Relaxed) || tx.is_closed() {
            break;
        }
    }
    drop(running);
    if let Some(rest) = pipeline.flush() {
        let _ = tx.blocking_send(rest);
    }
}

/// A started tap. Fields drop in declaration order, which is the only safe
/// teardown order: stop the device (no more IO proc calls), destroy the tap,
/// then free the context the IO proc was writing into.
struct Running {
    _device: ca::hardware::StartedDevice<ca::AggregateDevice>,
    _tap: ca::TapGuard,
    _ctx: Box<Ctx>,
}

fn open(frames: std_mpsc::SyncSender<Vec<f32>>) -> Result<(Running, u32), AudioError> {
    let tap_desc = ca::TapDesc::with_mono_global_tap_excluding_processes(&ns::Array::new());
    let tap = tap_desc.create_process_tap().map_err(|e| {
        device_err(
            "could not create the system audio tap (macOS 14.2+ needed)",
            e,
        )
    })?;
    let tap_uid = tap.uid().map_err(|e| device_err("tap uid", e))?;
    let asbd = tap.asbd().map_err(|e| device_err("tap format", e))?;
    let format = av::AudioFormat::with_asbd(&asbd)
        .ok_or_else(|| AudioError::Device("unsupported system audio format".into()))?
        .common_format();

    let sub_tap =
        cf::DictionaryOf::with_keys_values(&[ca::sub_device_keys::uid()], &[tap_uid.as_type_ref()]);
    let agg_desc = cf::DictionaryOf::with_keys_values(
        &[
            ca::aggregate_device_keys::is_private(),
            ca::aggregate_device_keys::tap_auto_start(),
            ca::aggregate_device_keys::name(),
            ca::aggregate_device_keys::uid(),
            ca::aggregate_device_keys::tap_list(),
        ],
        &[
            cf::Boolean::value_true().as_type_ref(),
            cf::Boolean::value_false(),
            cf::String::from_str(TAP_DEVICE_NAME).as_ref(),
            &cf::Uuid::new().to_cf_string(),
            &cf::ArrayOf::from_slice(&[sub_tap.as_ref()]),
        ],
    );

    let mut ctx = Box::new(Ctx { format, frames });
    let agg = ca::AggregateDevice::with_desc(&agg_desc)
        .map_err(|e| device_err("could not create the capture device", e))?;
    let proc_id = agg
        .create_io_proc_id(io_proc, Some(&mut *ctx))
        .map_err(|e| device_err("could not attach to the capture device", e))?;
    let device = ca::device_start(agg, Some(proc_id))
        .map_err(|e| device_err("could not start the capture device", e))?;
    Ok((
        Running {
            _device: device,
            _tap: tap,
            _ctx: ctx,
        },
        asbd.sample_rate as u32,
    ))
}

extern "C" fn io_proc(
    _device: ca::Device,
    _now: &cat::AudioTimeStamp,
    input: &cat::AudioBufList<1>,
    _input_time: &cat::AudioTimeStamp,
    _output: &mut cat::AudioBufList<1>,
    _output_time: &cat::AudioTimeStamp,
    ctx: Option<&mut Ctx>,
) -> os::Status {
    let Some(ctx) = ctx else {
        return os::Status::NO_ERR;
    };
    let buf = &input.buffers[0];
    let converted: Option<Vec<f32>> = match ctx.format {
        av::audio::CommonFormat::PcmF32 => samples::<f32>(buf).map(<[f32]>::to_vec),
        av::audio::CommonFormat::PcmF64 => {
            samples::<f64>(buf).map(|s| s.iter().map(|&x| x as f32).collect())
        }
        av::audio::CommonFormat::PcmI32 => {
            samples::<i32>(buf).map(|s| s.iter().map(|&x| x as f32 / i32::MAX as f32).collect())
        }
        av::audio::CommonFormat::PcmI16 => {
            samples::<i16>(buf).map(|s| s.iter().map(|&x| x as f32 / i16::MAX as f32).collect())
        }
        _ => None,
    };
    if let Some(frames) = converted {
        // Never block the audio thread; drop if the consumer is behind.
        let _ = ctx.frames.try_send(frames);
    }
    os::Status::NO_ERR
}

fn samples<T: Copy>(buf: &cat::AudioBuf) -> Option<&[T]> {
    let bytes = buf.data_bytes_size as usize;
    if bytes == 0 || buf.data.is_null() {
        return None;
    }
    let ptr = buf.data as *const T;
    if !(ptr as usize).is_multiple_of(std::mem::align_of::<T>()) {
        return None;
    }
    // SAFETY: Core Audio guarantees `data` points to `data_bytes_size` bytes
    // for the duration of the IO proc; alignment is checked above.
    Some(unsafe { std::slice::from_raw_parts(ptr, bytes / std::mem::size_of::<T>()) })
}
