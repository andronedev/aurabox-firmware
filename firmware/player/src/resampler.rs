//! Changes the rate of the sound by any small amount, without audible trace.

use crate::taps::{PHASES, ROWS, TAPS};

pub struct Resampler {
    /// The last samples, written twice so that `TAPS` of them always follow each other.
    past: [i16; 2 * TAPS],
    next: usize,
    /// Where the next output falls after the oldest central sample, in 65536ths.
    phase: u32,
    step: u32,
}

const ONE: u32 = 1 << 16;

impl Resampler {
    pub const fn new() -> Self {
        Self { past: [0; 2 * TAPS], next: 0, phase: 0, step: ONE }
    }

    pub fn reset(&mut self) {
        *self = Self { step: self.step, ..Self::new() };
    }

    /// Input samples per output sample, in 65536ths.
    pub fn set_step(&mut self, step: u32) {
        self.step = step.clamp(ONE / 4, ONE * 4);
    }

    /// Returns how much input was used and how much output was made.
    pub fn run(&mut self, input: &[i16], out: &mut [i16]) -> (usize, usize) {
        let (mut used, mut made) = (0, 0);
        loop {
            while self.phase >= ONE {
                let Some(sample) = input.get(used) else { return (used, made) };
                self.past[self.next] = *sample;
                self.past[self.next + TAPS] = *sample;
                self.next = (self.next + 1) % TAPS;
                self.phase -= ONE;
                used += 1;
            }
            let Some(room) = out.get_mut(made) else { return (used, made) };
            *room = self.interpolate();
            self.phase += self.step;
            made += 1;
        }
    }

    fn interpolate(&self) -> i16 {
        const SHIFT: u32 = 16 - PHASES.trailing_zeros();
        let past: &[i16; TAPS] = self.past[self.next..].first_chunk().unwrap_or(&[0; TAPS]);
        let row = (self.phase >> SHIFT) as usize;
        let between = (self.phase & ((1 << SHIFT) - 1)) as i32;
        let filter = |row: &[i16; TAPS]| {
            past.iter().zip(row).fold(0i32, |sum, (sample, tap)| sum + i32::from(*sample) * i32::from(*tap))
        };
        let (here, after) = (filter(&ROWS[row]) >> 4, filter(&ROWS[row + 1]) >> 4);
        // The difference between two rows is small: 16 bits hold it once shifted.
        let mixed = here + ((((after - here) >> 8) * between) >> (SHIFT - 8));
        ((mixed + (1 << 10)) >> 11).clamp(i16::MIN.into(), i16::MAX.into()) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    /// Noise left after removing the best sine of this frequency, in dB.
    fn cleanliness(frequency: f64, ratio: f64) -> f64 {
        let step = (ratio * f64::from(ONE)) as u32;
        let ratio = f64::from(step) / f64::from(ONE);
        let input: Vec<i16> =
            (0..12_000).map(|i| ((TAU * frequency * f64::from(i)).sin() * 20_000.0).round() as i16).collect();
        let mut out = vec![0; 10_000];
        let mut resampler = Resampler::new();
        resampler.set_step(step);
        let (_, made) = resampler.run(&input, &mut out);
        let out = &out[100..made.min(9_000)];
        let angle = |i: usize| TAU * frequency * ratio * i as f64;
        let sum = |value: &dyn Fn(f64, f64, f64) -> f64| -> f64 {
            out.iter().enumerate().map(|(i, y)| value(f64::from(*y), angle(i).cos(), angle(i).sin())).sum()
        };
        // Least squares: y = a cos + b sin.
        let (cc, ss, cs) = (sum(&|_, c, _| c * c), sum(&|_, _, s| s * s), sum(&|_, c, s| c * s));
        let (yc, ys) = (sum(&|y, c, _| y * c), sum(&|y, _, s| y * s));
        let determinant = cc * ss - cs * cs;
        let (a, b) = ((yc * ss - ys * cs) / determinant, (ys * cc - yc * cs) / determinant);
        let signal = sum(&|_, c, s| (a * c + b * s).powi(2));
        let noise = sum(&|y, c, s| (y - a * c - b * s).powi(2));
        10.0 * (signal / noise).log10()
    }

    #[test]
    fn a_slight_change_of_speed_leaves_no_trace() {
        for ratio in [0.998, 0.9996, 1.0, 1.002] {
            for (hertz, least) in [(100.0, 75.0), (1_000.0, 75.0), (8_000.0, 70.0), (15_000.0, 60.0)] {
                let found = cleanliness(hertz / 44_100.0, ratio);
                assert!(found > least, "{hertz} Hz at {ratio}: {found:.1} dB");
            }
        }
    }

    #[test]
    fn nothing_is_lost_between_calls() {
        let input: Vec<i16> = (0..2_000).map(|i| (i * 37 % 20_011) as i16).collect();
        let mut whole = vec![0; 1_900];
        let mut resampler = Resampler::new();
        resampler.set_step(ONE + 77);
        resampler.run(&input, &mut whole);
        let mut resampler = Resampler::new();
        resampler.set_step(ONE + 77);
        let mut pieces = vec![0; 1_900];
        let (mut used, mut made) = (0, 0);
        while made < 1_900 {
            let end = (used + 128).min(input.len());
            let room = (made + 57).min(1_900);
            let (more_used, more_made) = resampler.run(&input[used..end], &mut pieces[made..room]);
            used += more_used;
            made += more_made;
        }
        assert_eq!(whole, pieces);
    }
}
