//! Volume, and what protects the speaker: without a bass cut a 3 inch driver moves too
//! far on notes it cannot play. The original firmware cuts there too.

/// Volumes of the original firmware, tuned for this speaker, out of 1024. The last one
/// leaves 0.7 dB of margin.
const VOLUMES: [i32; 17] = [0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950];

/// Butterworth high-pass at 80 Hz, second order: b0, a1 and a2, out of 2^30.
const HIGH_PASS_44100: [i32; 3] = [1_065_126_044, -2_130_182_953, 1_056_579_398];
const HIGH_PASS_48000: [i32; 3] = [1_065_817_017, -2_131_575_544, 1_057_950_700];

/// Steps of the gain, from silence to its value: 512 samples, 12 ms.
const FADE: i32 = 512;

pub struct Shaper {
    filter: [i32; 3],
    /// Input and output of the filter, one and two samples ago, with 12 more bits.
    input: [i32; 2],
    output: [i32; 2],
    gain: i32,
    wanted: i32,
    fade: i32,
    last: i32,
}

impl Shaper {
    pub const fn new() -> Self {
        Self { filter: HIGH_PASS_44100, input: [0; 2], output: [0; 2], gain: 0, wanted: 0, fade: 0, last: 0 }
    }

    pub fn reset(&mut self) {
        *self = Self { filter: self.filter, gain: self.gain, wanted: self.wanted, ..Self::new() };
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.filter = if rate > 46_000 { HIGH_PASS_48000 } else { HIGH_PASS_44100 };
    }

    /// From 0 to 127, spread over the 17 volumes of the original.
    pub fn set_volume(&mut self, volume: u8) {
        let place = i32::from(volume.min(127)) * 16;
        let (step, rest) = ((place / 127) as usize, place % 127);
        let above = VOLUMES[(step + 1).min(16)];
        // 16 more bits, so that changes can be slow.
        self.wanted = (VOLUMES[step] << 16) + ((above - VOLUMES[step]) << 16) / 127 * rest;
    }

    pub fn fade_in(&mut self) {
        self.fade = 0;
        self.gain = self.wanted;
    }

    pub fn run(&mut self, samples: &mut [i16]) {
        const EXTRA: u32 = 12;
        let [b0, a1, a2] = self.filter.map(i64::from);
        let mut fade = self.fade;
        for sample in samples.iter_mut() {
            let x = i32::from(*sample) << EXTRA;
            let forward = i64::from(x) - 2 * i64::from(self.input[0]) + i64::from(self.input[1]);
            let sum = b0 * forward - a1 * i64::from(self.output[0]) - a2 * i64::from(self.output[1]);
            let y = ((sum + (1 << 29)) >> 30) as i32;
            self.input = [x, self.input[0]];
            self.output = [y, self.output[0]];

            // The gain follows the wish over about 6 ms: a jump would click.
            self.gain += (self.wanted - self.gain) >> 8;
            let mut out = ((i64::from(y) * i64::from(self.gain)) >> (26 + EXTRA)) as i32;
            if fade < FADE {
                out = out * fade / FADE;
                fade += 1;
            }
            out = out.clamp(i16::MIN.into(), i16::MAX.into());
            self.last = out;
            *sample = out as i16;
        }
        self.fade = fade;
    }

    /// The music stops short: lets the speaker come back to rest gently.
    pub fn fade_out(&mut self, samples: &mut [i16]) {
        for sample in samples {
            self.last -= self.last / 32 + self.last.signum();
            *sample = self.last as i16;
        }
        self.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    fn loudness(hertz: f64, volume: u8, amplitude: f64) -> f64 {
        let mut shaper = Shaper::new();
        shaper.set_volume(volume);
        shaper.fade_in();
        let mut samples: Vec<i16> =
            (0..44_100).map(|i| ((TAU * hertz * f64::from(i) / 44_100.0).sin() * amplitude) as i16).collect();
        shaper.run(&mut samples);
        let heard = &samples[22_050..];
        let power = heard.iter().map(|y| f64::from(*y).powi(2)).sum::<f64>() / heard.len() as f64;
        20.0 * ((2.0 * power).sqrt() / amplitude).log10()
    }

    #[test]
    fn the_bass_is_cut_and_the_rest_left_alone() {
        let top = 20.0 * (950.0f64 / 1024.0).log10();
        assert!((loudness(1_000.0, 127, 20_000.0) - top).abs() < 0.05);
        assert!((loudness(80.0, 127, 20_000.0) - top + 3.0).abs() < 0.1);
        assert!(loudness(20.0, 127, 20_000.0) < -23.0);
    }

    #[test]
    fn the_volume_rises_at_every_step_and_is_silent_at_zero() {
        let mut shaper = Shaper::new();
        let mut last = -1;
        for volume in 0..=127 {
            shaper.set_volume(volume);
            assert!(shaper.wanted > last);
            last = shaper.wanted;
        }
        assert_eq!(shaper.wanted, 950 << 16);
        shaper.set_volume(0);
        shaper.fade_in();
        let mut samples = [30_000; 64];
        shaper.run(&mut samples);
        assert_eq!(samples, [0; 64]);
    }

    #[test]
    fn a_sudden_end_does_not_click() {
        let mut shaper = Shaper::new();
        shaper.set_volume(127);
        shaper.fade_in();
        let mut samples: Vec<i16> =
            (0..5_000).map(|i| ((TAU * f64::from(i) / 100.0).sin() * 30_000.0) as i16).collect();
        shaper.run(&mut samples);
        let mut rest = [0; 1_000];
        shaper.fade_out(&mut rest);
        let steps = samples[4_999..].iter().chain(&rest).collect::<Vec<_>>();
        let largest = steps.windows(2).map(|pair| (i32::from(*pair[1]) - i32::from(*pair[0])).abs()).max();
        assert!(largest < Some(2_000), "{largest:?}");
        assert_eq!(rest[999], 0);
    }
}
