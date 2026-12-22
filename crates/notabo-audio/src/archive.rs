//! Saving a note's audio on this Mac, so it can be played back and reused.
//!
//! A recording session is a *take*. While it runs, each side is written as
//! it's sent to transcription (pauses left out), as its own 16 kHz mono WAV:
//! `take-<offset_ms>-me.wav` and `take-<offset_ms>-them.wav`. Each file's time
//! is that side's transcription time, and `offset_ms` is where the take starts
//! on the note's transcript timeline (a resumed note continues after its
//! earlier takes).
//!
//! When the take ends, [`finish_take`] merges the sides into one stereo file
//! (left = Me, right = Them) and compresses it to AAC:
//! `take-<offset_ms>.m4a`. WAVs are flushed every few seconds, so a crash
//! still leaves playable files; [`unfinished_takes`] finds them on launch.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use crate::{AudioError, SAMPLE_RATE};

/// Flush the WAV header this often (100 ms chunks), so a crash loses little.
const FLUSH_EVERY: u32 = 30;
/// AAC rate for the finished take. Lower rates make AAC drop to 8–12 kHz.
pub const AAC_BITS_PER_SEC: u32 = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Me,
    Them,
}

impl Side {
    fn suffix(self) -> &'static str {
        match self {
            Side::Me => "me",
            Side::Them => "them",
        }
    }
}

fn side_path(dir: &Path, offset_ms: u64, side: Side) -> PathBuf {
    dir.join(format!("take-{offset_ms}-{}.wav", side.suffix()))
}

type Wav = hound::WavWriter<BufWriter<File>>;

fn mono_spec() -> hound::WavSpec {
    hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    }
}

/// Writes one take's sides as they're recorded. Files are created on the
/// first audio, and finalized when this is dropped.
pub struct TakeWriter {
    dir: PathBuf,
    offset_ms: u64,
    sides: [(Side, Option<Wav>, u32); 2],
    failed: bool,
}

impl TakeWriter {
    pub fn new(dir: impl Into<PathBuf>, offset_ms: u64) -> Self {
        Self {
            dir: dir.into(),
            offset_ms,
            sides: [(Side::Me, None, 0), (Side::Them, None, 0)],
            failed: false,
        }
    }

    /// Appends audio to a side. After the first error nothing more is
    /// written, and only that first error is returned.
    pub fn write(&mut self, side: Side, samples: &[i16]) -> Result<(), AudioError> {
        if self.failed {
            return Ok(());
        }
        let result = self.try_write(side, samples);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn try_write(&mut self, side: Side, samples: &[i16]) -> Result<(), AudioError> {
        let err = |e: &dyn std::fmt::Display| AudioError::File(e.to_string());
        let (dir, offset_ms) = (self.dir.clone(), self.offset_ms);
        let (_, wav, since_flush) = self
            .sides
            .iter_mut()
            .find(|(s, ..)| *s == side)
            .expect("both sides");
        if wav.is_none() {
            fs::create_dir_all(&dir).map_err(|e| err(&e))?;
            *wav = Some(
                hound::WavWriter::create(side_path(&dir, offset_ms, side), mono_spec())
                    .map_err(|e| err(&e))?,
            );
        }
        let w = wav.as_mut().expect("just created");
        for &s in samples {
            w.write_sample(s).map_err(|e| err(&e))?;
        }
        *since_flush += 1;
        if *since_flush >= FLUSH_EVERY {
            *since_flush = 0;
            w.flush().map_err(|e| err(&e))?;
        }
        Ok(())
    }

    /// Finalizes the files and returns whether any audio was written.
    pub fn close(mut self) -> Result<bool, AudioError> {
        let mut wrote = false;
        for (_, wav, _) in &mut self.sides {
            if let Some(w) = wav.take() {
                wrote = true;
                w.finalize().map_err(|e| AudioError::File(e.to_string()))?;
            }
        }
        Ok(wrote)
    }
}

/// A finished (or still-WAV) take of a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    pub path: PathBuf,
    /// Where it starts on the note's transcript timeline.
    pub offset_ms: u64,
}

/// A note's takes, in order. Sides still being recorded aren't listed.
pub fn takes(dir: &Path) -> Vec<Take> {
    let mut found: Vec<Take> = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_prefix("take-") else {
            continue;
        };
        let (num, ext) = match stem.rsplit_once('.') {
            Some(x) => x,
            None => continue,
        };
        let Ok(offset_ms) = num.parse::<u64>() else {
            continue;
        };
        match ext {
            "m4a" => {
                found.retain(|t| t.offset_ms != offset_ms);
                found.push(Take { path, offset_ms });
            }
            // A merged take not compressed (yet).
            "wav" if !found.iter().any(|t| t.offset_ms == offset_ms) => {
                found.push(Take { path, offset_ms })
            }
            _ => {}
        }
    }
    found.sort_by_key(|t| t.offset_ms);
    found
}

/// `offset_ms`, or the next value after it that no take in `dir` uses yet.
/// Two recordings can start at the same transcript offset (the first one
/// produced no transcript); a 1 ms shift keeps them apart.
pub fn free_offset(dir: &Path, offset_ms: u64) -> u64 {
    let used = |o: u64| {
        [
            format!("take-{o}-me.wav"),
            format!("take-{o}-them.wav"),
            format!("take-{o}.wav"),
            format!("take-{o}.m4a"),
            format!("take-{o}.part.m4a"),
        ]
        .iter()
        .any(|f| dir.join(f).exists())
    };
    let mut o = offset_ms;
    while used(o) {
        o += 1;
    }
    o
}

/// Takes whose sides were never merged (the app quit or crashed while
/// recording), as `offset_ms` values.
pub fn unfinished_takes(dir: &Path) -> Vec<u64> {
    let mut v: Vec<u64> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix("take-")?;
            let num = rest
                .strip_suffix("-me.wav")
                .or_else(|| rest.strip_suffix("-them.wav"))?;
            num.parse().ok()
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// A side's samples, streamed. A WAV whose header wasn't updated (crash
/// before a flush) is read up to its last flush; a missing side is empty.
fn read_side(path: &Path) -> Box<dyn Iterator<Item = i16>> {
    match hound::WavReader::open(path) {
        Ok(r) => Box::new(r.into_samples::<i16>().map_while(Result::ok)),
        Err(_) => Box::new(std::iter::empty()),
    }
}

/// Merges a take's sides into a stereo WAV (left = Me, right = Them; the
/// shorter side padded with silence) and returns its path. The side files
/// are removed. Returns `None` if the take has no audio.
pub fn merge_take(dir: &Path, offset_ms: u64) -> Result<Option<PathBuf>, AudioError> {
    let err = |e: &dyn std::fmt::Display| AudioError::File(e.to_string());
    let (me_path, them_path) = (
        side_path(dir, offset_ms, Side::Me),
        side_path(dir, offset_ms, Side::Them),
    );
    let (mut me, mut them) = (
        read_side(&me_path).peekable(),
        read_side(&them_path).peekable(),
    );
    if me.peek().is_none() && them.peek().is_none() {
        let _ = fs::remove_file(&me_path);
        let _ = fs::remove_file(&them_path);
        return Ok(None);
    }
    let out = dir.join(format!("take-{offset_ms}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        ..mono_spec()
    };
    // Sample by sample, so a long meeting doesn't load into memory.
    let mut w = hound::WavWriter::create(&out, spec).map_err(|e| err(&e))?;
    loop {
        let (l, r) = (me.next(), them.next());
        if l.is_none() && r.is_none() {
            break;
        }
        w.write_sample(l.unwrap_or(0)).map_err(|e| err(&e))?;
        w.write_sample(r.unwrap_or(0)).map_err(|e| err(&e))?;
    }
    w.finalize().map_err(|e| err(&e))?;
    fs::remove_file(&me_path).ok();
    fs::remove_file(&them_path).ok();
    Ok(Some(out))
}

/// Merges a take and compresses it to `take-<offset_ms>.m4a`, removing the
/// WAVs once the AAC file checks out. If compressing isn't possible, the
/// stereo WAV is kept instead. Returns the take's file.
pub fn finish_take(dir: &Path, offset_ms: u64) -> Result<Option<PathBuf>, AudioError> {
    let Some(wav) = merge_take(dir, offset_ms)? else {
        return Ok(None);
    };
    #[cfg(target_os = "macos")]
    {
        // Written under a name `takes` skips, so a half-written file is never
        // offered for playback.
        let part = dir.join(format!("take-{offset_ms}.part.m4a"));
        let m4a = dir.join(format!("take-{offset_ms}.m4a"));
        if compress(&wav, &part).is_ok() && fs::rename(&part, &m4a).is_ok() {
            fs::remove_file(&wav).ok();
            return Ok(Some(m4a));
        }
        fs::remove_file(&part).ok();
    }
    Ok(Some(wav))
}

/// `afconvert` (part of macOS) to AAC, then checks the duration matches.
#[cfg(target_os = "macos")]
fn compress(wav: &Path, m4a: &Path) -> Result<(), AudioError> {
    use std::process::Command;
    let err = |m: String| AudioError::File(m);
    let status = Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", "aac", "-b"])
        .arg(AAC_BITS_PER_SEC.to_string())
        .arg(wav)
        .arg(m4a)
        .output()
        .map_err(|e| err(e.to_string()))?;
    if !status.status.success() {
        return Err(err(String::from_utf8_lossy(&status.stderr).into_owned()));
    }
    let (want, got) = (duration_secs(wav)?, duration_secs(m4a)?);
    if (want - got).abs() > 0.5 {
        return Err(err(format!("AAC is {got:.1} s, WAV {want:.1} s")));
    }
    Ok(())
}

/// A file's length as `afinfo` reports it.
#[cfg(target_os = "macos")]
pub fn duration_secs(path: &Path) -> Result<f64, AudioError> {
    let out = std::process::Command::new("/usr/bin/afinfo")
        .arg(path)
        .output()
        .map_err(|e| AudioError::File(e.to_string()))?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.trim().strip_prefix("estimated duration:"))
        .and_then(|v| v.trim().trim_end_matches(" sec").parse().ok())
        .ok_or_else(|| AudioError::File(format!("no duration for {}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, v: i16) -> Vec<i16> {
        vec![v; n]
    }

    #[test]
    fn sides_merge_into_left_me_right_them_padded_with_silence() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TakeWriter::new(dir.path(), 5_000);
        w.write(Side::Me, &tone(1_600, 100)).unwrap();
        w.write(Side::Me, &tone(1_600, 100)).unwrap();
        w.write(Side::Them, &tone(1_600, -200)).unwrap();
        assert!(w.close().unwrap());
        assert_eq!(unfinished_takes(dir.path()), [5_000]);

        let out = merge_take(dir.path(), 5_000).unwrap().unwrap();
        let mut r = hound::WavReader::open(&out).unwrap();
        assert_eq!(r.spec().channels, 2);
        let s: Vec<i16> = r.samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(s.len(), 3_200 * 2);
        assert_eq!((s[0], s[1]), (100, -200), "left is Me, right is Them");
        assert_eq!(
            (s[3_200 * 2 - 2], s[3_200 * 2 - 1]),
            (100, 0),
            "Them padded"
        );
        assert!(unfinished_takes(dir.path()).is_empty(), "sides removed");
        assert_eq!(
            takes(dir.path()),
            [Take {
                path: out,
                offset_ms: 5_000
            }]
        );
    }

    #[test]
    fn two_takes_at_the_same_offset_both_keep_their_audio() {
        let dir = tempfile::tempdir().unwrap();
        let first = free_offset(dir.path(), 0);
        let mut w = TakeWriter::new(dir.path(), first);
        w.write(Side::Me, &tone(1_600, 1)).unwrap();
        w.close().unwrap();
        // Resumed before the first take was finished, with no transcript yet.
        let second = free_offset(dir.path(), 0);
        assert_eq!((first, second), (0, 1));
        let mut w = TakeWriter::new(dir.path(), second);
        w.write(Side::Me, &tone(1_600, 2)).unwrap();
        w.close().unwrap();
        merge_take(dir.path(), first).unwrap().unwrap();
        merge_take(dir.path(), second).unwrap().unwrap();
        let firsts: Vec<i16> = takes(dir.path())
            .iter()
            .map(|t| {
                hound::WavReader::open(&t.path)
                    .unwrap()
                    .samples::<i16>()
                    .next()
                    .unwrap()
                    .unwrap()
            })
            .collect();
        assert_eq!(firsts, [1, 2]);
        assert_eq!(free_offset(dir.path(), 0), 2, "merged takes count as used");
    }

    #[test]
    fn a_take_still_compressing_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("take-0.part.m4a"), b"").unwrap();
        assert!(takes(dir.path()).is_empty());
        assert_eq!(free_offset(dir.path(), 0), 1);
    }

    #[test]
    fn nothing_written_means_no_files_and_no_take() {
        let dir = tempfile::tempdir().unwrap();
        let take_dir = dir.path().join("note");
        assert!(!TakeWriter::new(&take_dir, 0).close().unwrap());
        assert!(!take_dir.exists());
        assert_eq!(finish_take(&take_dir, 0).unwrap(), None);
    }

    #[test]
    fn a_crash_before_finalizing_still_leaves_flushed_audio() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TakeWriter::new(dir.path(), 0);
        for _ in 0..FLUSH_EVERY {
            w.write(Side::Me, &tone(1_600, 7)).unwrap();
        }
        std::mem::forget(w); // no finalize, as if the app died
        let out = merge_take(dir.path(), 0).unwrap().unwrap();
        let n = hound::WavReader::open(out).unwrap().len();
        assert_eq!(n as usize, FLUSH_EVERY as usize * 1_600 * 2);
    }

    #[test]
    fn a_write_error_is_reported_once_then_writing_stops() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        fs::write(&blocker, b"x").unwrap();
        let mut w = TakeWriter::new(blocker.join("cant"), 0);
        assert!(w.write(Side::Me, &tone(10, 1)).is_err());
        assert!(w.write(Side::Me, &tone(10, 1)).is_ok());
    }

    #[test]
    fn takes_are_listed_in_timeline_order_preferring_aac() {
        let dir = tempfile::tempdir().unwrap();
        for f in [
            "take-9000.wav",
            "take-0.m4a",
            "take-9000.m4a",
            "take-12-me.wav",
            "notes.txt",
        ] {
            fs::write(dir.path().join(f), b"").unwrap();
        }
        let t: Vec<(u64, String)> = takes(dir.path())
            .into_iter()
            .map(|t| {
                (
                    t.offset_ms,
                    t.path.file_name().unwrap().to_string_lossy().into(),
                )
            })
            .collect();
        assert_eq!(
            t,
            [(0, "take-0.m4a".into()), (9000, "take-9000.m4a".into())]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finishing_compresses_to_aac_of_the_same_length() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TakeWriter::new(dir.path(), 0);
        // 3 s of a 440 Hz tone on Me, silence on Them.
        let wave: Vec<i16> = (0..48_000)
            .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 8_000.0) as i16)
            .collect();
        for c in wave.chunks(1_600) {
            w.write(Side::Me, c).unwrap();
            w.write(Side::Them, &tone(c.len(), 0)).unwrap();
        }
        w.close().unwrap();
        let out = finish_take(dir.path(), 0).unwrap().unwrap();
        assert_eq!(out.extension().unwrap(), "m4a");
        assert!((duration_secs(&out).unwrap() - 3.0).abs() < 0.2);
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into())
            .collect();
        assert_eq!(names, ["take-0.m4a"], "WAVs removed");
        assert!(fs::metadata(&out).unwrap().len() < 48_000, "compressed");
    }
}
