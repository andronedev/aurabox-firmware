//! Volume, and what protects the speaker: without a bass cut a 3 inch driver moves too
//! far on notes it cannot play. The original firmware cuts there too.

/// 0.7 dB under the most the converter can give.
const CEILING: i32 = 30_400;

/// Volumes of the original firmware, tuned for this speaker, out of 1024. The last one
/// leaves 0.7 dB of margin.
const VOLUMES: [i32; 17] = [0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950];

/// What depends on the rate.
struct Rate {
    /// Butterworth high-pass at 80 Hz, second order: b0, a1 and a2, out of 2^30.
    high_pass: [i32; 3],
    /// 170 and 75 Hz, for filters of the second order, out of 2^20.
    bass: i32,
    deep: i32,
    /// 3 kHz, 350 and 75 Hz, for filters of the first order, out of 2^16.
    treble: i32,
    warm: i32,
    deeper: i32,
}

static CD: Rate = Rate {
    high_pass: [1_065_126_044, -2_130_182_953, 1_056_579_398],
    bass: 25_387,
    deep: 11_200,
    treble: 22_787,
    warm: 3_187,
    deeper: 696,
};
static VIDEO: Rate = Rate {
    high_pass: [1_065_817_017, -2_131_575_544, 1_057_950_700],
    bass: 23_296,
    deep: 10_278,
    treble: 21_256,
    warm: 2_930,
    deeper: 639,
};

/// What is added to the music at most, out of 1024.
struct Sound {
    /// Late by half a turn above 170 Hz, it also takes 2 to 3 dB away around 370 Hz, where
    /// a small box sounds hollow.
    bass: i32,
    treble: i32,
    /// Harmonics of the notes too low for the driver: the ear puts the note back.
    ghost: i32,
    /// Makes quiet music louder, and loud music less so.
    density: i32,
}

const SOUNDS: [Sound; 3] = [
    Sound { bass: 2_200, treble: 390, ghost: 0, density: 0 },
    Sound { bass: 2_200, treble: 390, ghost: 1_800, density: 0 },
    Sound { bass: 2_600, treble: 390, ghost: 2_300, density: 1_024 },
];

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
    /// The deepest notes, how loud they are, and their harmonics.
    deep: [i32; 3],
    depth: i32,
    ghost: i32,
    /// The bass and the density added, out of 65536: less for a while when there is no
    /// room for them.
    boost: i32,
    density: i32,
    /// How loud the music is.
    level: i32,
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
            deep: [0; 3],
            depth: 0,
            ghost: 0,
            boost: 0,
            density: 0,
            level: 0,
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
        let rate = self.rate;
        let sound = &SOUNDS[usize::from(self.sound).min(SOUNDS.len() - 1)];
        // Never more than the converter can give: the louder, the less is added.
        let room = (1 << 20) / ((self.gain >> 16) + 1) - 1_024;
        let quiet = (1_024 - (self.level >> EXTRA) * 3 / 32).max(0);
        let most_density = (quiet * sound.density / 1_024).min(room) << 6;
        let most_boost = sound.bass.min(((room + 1_024) << 10) / (1_024 + (self.density >> 6)) - 1_024).max(0) << 6;
        let (treble, ghost) = (sound.treble.min(room), sound.ghost.min(room));

        for sample in samples.iter_mut() {
            let music = i32::from(*sample) << EXTRA;
            let [bass, slope, deep] = &mut self.deep;
            follow(bass, slope, music, rate.deep);
            *deep += part(*bass - *deep, rate.deeper, 16);
            // Its size has the harmonics 2 and 4, its clipped shape 3 and 5.
            let size = deep.abs();
            self.depth = size.max(self.depth - (self.depth >> 12));
            let shape = size + 2 * (*deep).clamp(-self.depth / 2, self.depth / 2);
            self.ghost += part(shape - self.ghost, rate.warm, 16);

            let x = music + part(self.ghost, ghost, 10);
            let [b0, a1, a2] = rate.high_pass.map(i64::from);
            let forward = i64::from(x) - 2 * i64::from(self.input[0]) + i64::from(self.input[1]);
            let sum = b0 * forward - a1 * i64::from(self.output[0]) - a2 * i64::from(self.output[1]);
            let y = ((sum + (1 << 29)) >> 30) as i32;
            self.input = [x, self.input[0]];
            self.output = [y, self.output[0]];

            follow(&mut self.bass, &mut self.slope, y, rate.bass);
            self.dull += part(y - self.dull, rate.treble, 16);
            self.level += (y.abs() - self.level) >> 12;
            let full = y + part(y - self.dull, treble, 10) + part(self.bass, self.boost, 16);
            let full = i64::from(full) + ((i64::from(full) * i64::from(self.density)) >> 16);

            // The gain follows the wish over about 6 ms: a jump would click.
            self.gain += (self.wanted - self.gain) >> 8;
            let mut out = ((full * i64::from(self.gain)) >> (26 + EXTRA)) as i32;
            // What is added gives way in less than 1 ms and comes back in half a second.
            if out.abs() > CEILING {
                self.boost -= self.boost >> 5;
                self.density -= self.density >> 5;
            } else {
                approach(&mut self.boost, most_boost);
                approach(&mut self.density, most_density);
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

fn part(value: i32, factor: i32, bits: u32) -> i32 {
    ((i64::from(value) * i64::from(factor)) >> bits) as i32
}

/// A low-pass of the second order, as flat as possible: `low` follows `input`, `slope` is
/// its speed.
fn follow(low: &mut i32, slope: &mut i32, input: i32, factor: i32) {
    *low += part(*slope, factor, 20);
    // 1.41 times the slope.
    let push = input - *low - *slope - (*slope >> 2) - (*slope >> 3) - (*slope >> 5);
    *slope += part(push, factor, 20);
}

fn approach(value: &mut i32, wanted: i32) {
    let change = wanted - *value;
    *value += change / (1 << 14) + change.signum();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    /// Two seconds of notes, as (Hz, amplitude), in the pieces the player asks for.
    fn play(sound: u8, volume: u8, notes: &[(f64, f64)]) -> Vec<i16> {
        let mut shaper = Shaper::new();
        shaper.set_volume(volume);
        shaper.set_sound(sound);
        shaper.fade_in();
        let sample = |i| notes.iter().map(|(hertz, size)| (TAU * hertz * f64::from(i) / 44_100.0).sin() * size).sum::<f64>();
        let mut samples: Vec<i16> = (0..88_200).map(|i| sample(i) as i16).collect();
        samples.chunks_mut(64).for_each(|piece| shaper.run(piece));
        samples.split_off(44_100)
    }

    /// How large one frequency is.
    fn size(samples: &[i16], hertz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, sample) in samples.iter().enumerate() {
            let turn = TAU * hertz * i as f64 / 44_100.0;
            re += f64::from(*sample) * turn.cos();
            im += f64::from(*sample) * turn.sin();
        }
        2.0 * re.hypot(im) / samples.len() as f64
    }

    fn decibels(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    /// What a sound adds to a note, the volume left out.
    fn added(sound: u8, volume: u8, hertz: f64, amplitude: f64) -> f64 {
        let mut shaper = Shaper::new();
        shaper.set_volume(volume);
        let gain = f64::from(shaper.wanted) / f64::from(1 << 26);
        decibels(size(&play(sound, volume, &[(hertz, amplitude)]), hertz) / amplitude / gain)
    }

    #[test]
    fn the_bass_rises_the_hollow_goes_and_the_deepest_is_cut() {
        for (hertz, wanted) in [(80.0, 6.3), (100.0, 7.2), (150.0, 6.1), (370.0, -3.0), (1_500.0, 0.3), (10_000.0, 2.2)] {
            let found = added(0, 64, hertz, 3_000.0);
            assert!((found - wanted).abs() < 0.5, "{found} dB at {hertz} Hz");
        }
        assert!(added(0, 64, 20.0, 3_000.0) < -12.0);
    }

    #[test]
    fn the_ear_finds_the_deep_notes_in_their_harmonics() {
        let deep = 50.0;
        let (without, with) = (play(0, 64, &[(deep, 6_000.0)]), play(1, 64, &[(deep, 6_000.0)]));
        for (rank, least) in [(2.0, -6.0), (3.0, -12.0)] {
            let harmonic = |samples: &[i16]| decibels(size(samples, rank * deep) / size(samples, deep));
            assert!(harmonic(&without) < -40.0);
            assert!(harmonic(&with) > least, "harmonic {rank}: {} dB", harmonic(&with));
        }
        // Voices stay as they are.
        for hertz in [150.0, 250.0] {
            let voice = play(1, 64, &[(hertz, 6_000.0)]);
            let harmonic = decibels(size(&voice, 2.0 * hertz) / size(&voice, hertz));
            assert!(harmonic < -26.0, "{harmonic} dB above {hertz} Hz");
        }
    }

    #[test]
    fn quiet_music_comes_closer_and_loud_music_stays() {
        let denser = |amplitude| added(2, 64, 1_000.0, amplitude) - added(1, 64, 1_000.0, amplitude);
        assert!((4.5..6.1).contains(&denser(1_500.0)), "{} dB", denser(1_500.0));
        assert!((2.0..4.5).contains(&denser(8_000.0)), "{} dB", denser(8_000.0));
        assert!((-0.3..1.0).contains(&denser(22_000.0)), "{} dB", denser(22_000.0));
    }

    #[test]
    fn nothing_asks_for_more_than_there_is() {
        for sound in 0..3 {
            for volume in [40, 64, 90, 110, 127] {
                for notes in [[(50.0, 16_000.0), (900.0, 16_000.0)], [(90.0, 24_000.0), (3_000.0, 8_000.0)]] {
                    let samples = play(sound, volume, &notes);
                    let cut = samples.iter().filter(|y| y.unsigned_abs() >= 32_767).count();
                    assert!(cut * 500 < samples.len(), "{cut} samples cut, sound {sound}, volume {volume}, {notes:?}");
                }
            }
        }
        // At the top little is added, as in the original.
        assert!(added(2, 127, 150.0, 3_000.0) < 1.5, "{} dB", added(2, 127, 150.0, 3_000.0));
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
