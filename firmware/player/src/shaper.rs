//! Volume, and what protects the speaker: without a bass cut a 3 inch driver moves too
//! far on notes it cannot play. The original firmware cuts there too.

/// 0.7 dB under the most the converter can give.
const CEILING: i32 = 30_400;

/// Volumes of the original firmware, tuned for this speaker, out of 1024. The last one
/// leaves 0.7 dB of margin.
const VOLUMES: [i32; 17] = [0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950];

/// What depends on the rate: a Butterworth high-pass at 80 Hz, second order (b0, a1 and
/// a2, out of 2^30), then the bass at 170 Hz (out of 2^20) and the treble at 3 kHz (2^16).
struct Rate {
    high_pass: [i32; 3],
    bass: i32,
    treble: i32,
}

static CD: Rate = Rate { high_pass: [1_065_126_044, -2_130_182_953, 1_056_579_398], bass: 25_387, treble: 22_787 };
static VIDEO: Rate = Rate { high_pass: [1_065_817_017, -2_131_575_544, 1_057_950_700], bass: 23_296, treble: 21_256 };

/// Out of 1024: how much bass and treble is added to the music, at most.
struct Sound {
    bass: i32,
    treble: i32,
}

/// As recorded, then +6 dB, then +10 dB. The bass is added late by half a turn above
/// 170 Hz: it also takes 2 to 3 dB away around 370 Hz, where a small box sounds hollow.
const SOUNDS: [Sound; 3] =
    [Sound { bass: 0, treble: 0 }, Sound { bass: 1_000, treble: 260 }, Sound { bass: 2_200, treble: 390 }];

/// Steps of the gain, from silence to its value: 512 samples, 12 ms.
const FADE: i32 = 512;
/// Bits added to the samples in the filters.
const EXTRA: u32 = 12;

pub struct Shaper {
    rate: &'static Rate,
    /// Input and output of the high-pass, one and two samples ago.
    input: [i32; 2],
    output: [i32; 2],
    /// The bass and its speed of change, and all but the treble.
    bass: i32,
    slope: i32,
    dull: i32,
    /// The bass added, out of 65536: less for a while when there is no room for it.
    boost: i32,
    sound: u8,
    gain: i32,
    wanted: i32,
    fade: i32,
    last: i32,
}

impl Shaper {
    pub const fn new() -> Self {
        Self {
            rate: &CD,
            input: [0; 2],
            output: [0; 2],
            bass: 0,
            slope: 0,
            dull: 0,
            boost: 0,
            sound: 0,
            gain: 0,
            wanted: 0,
            fade: 0,
            last: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self { rate: self.rate, sound: self.sound, gain: self.gain, wanted: self.wanted, ..Self::new() };
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.rate = if rate > 46_000 { &VIDEO } else { &CD };
    }

    pub fn set_sound(&mut self, sound: u8) {
        self.sound = sound;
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
        // Never more than the converter can give: the louder, the less is added.
        let room = (1 << 20) / ((self.gain >> 16) + 1) - 1_024;
        let sound = &SOUNDS[usize::from(self.sound).min(SOUNDS.len() - 1)];
        let (most, treble) = (sound.bass.min(room) << 6, i64::from(sound.treble.min(room)));
        let [b0, a1, a2] = self.rate.high_pass.map(i64::from);
        let (low, high) = (i64::from(self.rate.bass), i64::from(self.rate.treble));
        for sample in samples.iter_mut() {
            let x = i32::from(*sample) << EXTRA;
            let forward = i64::from(x) - 2 * i64::from(self.input[0]) + i64::from(self.input[1]);
            let sum = b0 * forward - a1 * i64::from(self.output[0]) - a2 * i64::from(self.output[1]);
            let y = ((sum + (1 << 29)) >> 30) as i32;
            self.input = [x, self.input[0]];
            self.output = [y, self.output[0]];

            self.bass += ((low * i64::from(self.slope)) >> 20) as i32;
            // 1.41 times the slope: as flat as possible.
            let push = y - self.bass - self.slope - (self.slope >> 2) - (self.slope >> 3) - (self.slope >> 5);
            self.slope += ((low * i64::from(push)) >> 20) as i32;
            self.dull += ((high * i64::from(y - self.dull)) >> 16) as i32;
            let bright = y + ((treble * i64::from(y - self.dull)) >> 10) as i32;
            let full = i64::from(bright) + ((i64::from(self.boost) * i64::from(self.bass)) >> 16);

            // The gain follows the wish over about 6 ms: a jump would click.
            self.gain += (self.wanted - self.gain) >> 8;
            let mut out = ((full * i64::from(self.gain)) >> (26 + EXTRA)) as i32;
            // The bass gives way in less than 1 ms and comes back in half a second.
            if out.abs() > CEILING {
                self.boost -= self.boost >> 5;
            } else {
                let change = most - self.boost;
                self.boost += change / (1 << 14) + change.signum();
            }
            if self.fade < FADE {
                out = out * self.fade / FADE;
                self.fade += 1;
            }
            self.last = out.clamp(i16::MIN.into(), i16::MAX.into());
            *sample = self.last as i16;
        }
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

    fn with_sound(sound: u8, hertz: f64, volume: u8, amplitude: f64) -> (f64, i32) {
        let mut shaper = Shaper::new();
        shaper.set_volume(volume);
        shaper.set_sound(sound);
        shaper.fade_in();
        let mut samples: Vec<i16> =
            (0..88_200).map(|i| ((TAU * hertz * f64::from(i) / 44_100.0).sin() * amplitude) as i16).collect();
        shaper.run(&mut samples);
        let heard = &samples[66_150..];
        let power = heard.iter().map(|y| f64::from(*y).powi(2)).sum::<f64>() / heard.len() as f64;
        let peak = heard.iter().map(|y| i32::from(*y).abs()).max().unwrap();
        (20.0 * ((2.0 * power).sqrt() / amplitude).log10(), peak)
    }

    #[test]
    fn the_sounds_add_bass_and_take_the_hollow_away() {
        let added = |sound, hertz| with_sound(sound, hertz, 64, 3_000.0).0 - with_sound(0, hertz, 64, 3_000.0).0;
        for (sound, bass) in [(1, 5.0), (2, 8.5)] {
            assert!((added(sound, 80.0) - bass).abs() < 1.0, "{} dB", added(sound, 80.0));
            assert!((-4.0..-1.0).contains(&added(sound, 370.0)), "{} dB", added(sound, 370.0));
            assert!(added(sound, 1_500.0).abs() < 0.8, "{} dB", added(sound, 1_500.0));
            assert!((1.5..3.0).contains(&added(sound, 10_000.0)), "{} dB", added(sound, 10_000.0));
        }
    }

    #[test]
    fn the_bass_never_asks_for_more_than_there_is() {
        for volume in [40, 64, 90, 110, 127] {
            for hertz in [80.0, 110.0, 150.0] {
                let (_, peak) = with_sound(2, hertz, volume, 32_000.0);
                assert!(peak < 31_300, "{peak} at {hertz} Hz, volume {volume}");
            }
        }
        // At the top little is added, as in the original.
        assert!(with_sound(2, 100.0, 127, 3_000.0).0 - with_sound(0, 100.0, 127, 3_000.0).0 < 1.0);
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
