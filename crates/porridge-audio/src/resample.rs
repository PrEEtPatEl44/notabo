//! Streaming sample-rate conversion for speech: a windowed-sinc low-pass
//! (so nothing above the new Nyquist folds back as noise) followed by linear
//! interpolation. Good enough for speech-to-text; state carries across calls,
//! so feeding audio in any chunk sizes gives the same output.

use std::f32::consts::PI;

const TAPS: usize = 63;

pub struct Resampler {
    input_rate: u32,
    step: f64,
    /// Low-pass taps; empty when no filtering is needed.
    taps: Vec<f32>,
    /// The last `TAPS - 1` input samples, for the filter.
    history: Vec<f32>,
    /// Filtered samples not yet consumed by interpolation.
    buf: Vec<f32>,
    /// Position of the next output sample within `buf`.
    pos: f64,
}

impl Resampler {
    pub fn new(input_rate: u32, output_rate: u32) -> Self {
        let input_rate = input_rate.max(1);
        let taps = if input_rate > output_rate {
            // Cut off a little below the output Nyquist frequency.
            let cutoff = 0.45 * output_rate as f32 / input_rate as f32;
            low_pass(cutoff)
        } else {
            Vec::new()
        };
        Self {
            input_rate,
            step: input_rate as f64 / output_rate as f64,
            history: vec![0.0; taps.len().saturating_sub(1)],
            taps,
            buf: Vec::new(),
            pos: 0.0,
        }
    }

    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.taps.is_empty() {
            self.buf.extend_from_slice(input);
        } else {
            let n = self.taps.len();
            let mut window = std::mem::take(&mut self.history);
            window.extend_from_slice(input);
            for i in 0..input.len() {
                let acc: f32 = window[i..i + n]
                    .iter()
                    .zip(&self.taps)
                    .map(|(x, h)| x * h)
                    .sum();
                self.buf.push(acc);
            }
            self.history = window[window.len() - (n - 1)..].to_vec();
        }

        if (self.step - 1.0).abs() < f64::EPSILON {
            return std::mem::take(&mut self.buf);
        }
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 1);
        while self.pos + 1.0 < self.buf.len() as f64 {
            let i = self.pos as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(self.buf[i] + (self.buf[i + 1] - self.buf[i]) * frac);
            self.pos += self.step;
        }
        let consumed = (self.pos as usize).min(self.buf.len());
        self.buf.drain(..consumed);
        self.pos -= consumed as f64;
        out
    }
}

/// Blackman-windowed sinc low-pass; `cutoff` is a fraction of the input rate.
fn low_pass(cutoff: f32) -> Vec<f32> {
    let m = (TAPS - 1) as f32;
    let mut taps: Vec<f32> = (0..TAPS)
        .map(|i| {
            let x = i as f32 - m / 2.0;
            let sinc = if x == 0.0 {
                2.0 * cutoff
            } else {
                (2.0 * PI * cutoff * x).sin() / (PI * x)
            };
            let w = 0.42 - 0.5 * (2.0 * PI * i as f32 / m).cos()
                + 0.08 * (4.0 * PI * i as f32 / m).cos();
            sinc * w
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, rate: u32, secs: f32) -> Vec<f32> {
        (0..(rate as f32 * secs) as usize)
            .map(|i| 0.5 * (2.0 * PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Zero crossings per second ≈ 2 × frequency.
    fn freq_of(x: &[f32], rate: u32) -> f32 {
        let crossings = x
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        crossings as f32 / 2.0 / (x.len() as f32 / rate as f32)
    }

    #[test]
    fn keeps_speech_band_tones() {
        for rate in [44_100, 48_000, 24_000, 8_000] {
            let mut r = Resampler::new(rate, 16_000);
            let out = r.process(&tone(1_000.0, rate, 1.0));
            let expected = 16_000.0;
            assert!(
                (out.len() as f32 - expected).abs() < expected * 0.01,
                "{rate}: {} samples",
                out.len()
            );
            let body = &out[200..out.len() - 200];
            assert!((freq_of(body, 16_000) - 1_000.0).abs() < 10.0, "{rate}");
            assert!(
                (rms(body) - 0.5 / 2f32.sqrt()).abs() < 0.03,
                "{rate}: rms {}",
                rms(body)
            );
        }
    }

    #[test]
    fn removes_tones_above_the_new_nyquist() {
        // 12 kHz would alias to 4 kHz at 16 kHz without the low-pass.
        let mut r = Resampler::new(48_000, 16_000);
        let out = r.process(&tone(12_000.0, 48_000, 1.0));
        assert!(rms(&out[200..]) < 0.01, "rms {}", rms(&out[200..]));
    }

    #[test]
    fn chunk_sizes_do_not_change_the_output() {
        let input = tone(440.0, 44_100, 0.5);
        let whole = Resampler::new(44_100, 16_000).process(&input);
        let mut r = Resampler::new(44_100, 16_000);
        let mut pieces = Vec::new();
        let mut rest = &input[..];
        for size in [97, 1, 13, 512, 3, 2048].iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (head, tail) = rest.split_at((*size).min(rest.len()));
            pieces.extend(r.process(head));
            rest = tail;
        }
        assert_eq!(whole.len(), pieces.len());
        for (a, b) in whole.iter().zip(&pieces) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn same_rate_is_passthrough() {
        let input = tone(300.0, 16_000, 0.1);
        assert_eq!(Resampler::new(16_000, 16_000).process(&input), input);
    }
}
