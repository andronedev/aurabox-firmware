//! Volume, and what protects the speaker: without a bass cut a 3 inch driver moves too
//! far on notes it cannot play. The original firmware cuts there too.

use crate::sounds;

/// 0.7 dB under the most the converter can give.
const CEILING: i32 = 30_400;

/// Volumes of the original firmware, tuned for this speaker, out of 1024. The last one
/// leaves 0.7 dB of margin.
const VOLUMES: [i32; 17] = [0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950];

/// How much of the bass is added at these volumes, out of 1024. At a quiet volume the ear
/// loses the bass first, and the driver has some left to give: 4 dB more at step 4.
const QUIET_BASS: [i32; 17] =
    [2_048, 2_048, 2_048, 2_048, 2_048, 1_700, 1_450, 1_240, 1_024, 1_024, 1_024, 1_024, 1_024, 1_024, 1_024, 1_024, 1_024];

/// A filter of the second order: b0, b1, b2, a1 and a2, out of 2^29.
pub type Filter = [i32; 5];

/// A sound: a high-pass, the bass, then two filters for the voices and the highs.
pub type Filters = [Filter; 4];
const BASS: usize = 1;

/// Lets everything through.
const OPEN: Filter = [1 << 29, 0, 0, 0, 0];

/// High-pass at 80 Hz, at 44.1 and 48 kHz: whatever the sound, it spares the driver.
static CUTS: [Filter; 2] = [
    [532_563_022, -1_065_126_044, 532_563_022, -1_065_091_476, 528_289_699],
    [532_916_482, -1_065_832_963, 532_916_482, -1_065_803_836, 528_991_179],
];

/// What the bass of each sound adds to a note, in 1024ths of it: 8, 11.5 and at most 12 dB.
const BASS_ADDS: [i32; 3] = [1_548, 2_825, 3_072];
/// The same for the highs: 9 dB.
const HIGHS_ADD: i32 = 1_862;

/// Steps of the gain, from silence to its value: 512 samples, 12 ms.
const FADE: i32 = 512;
/// Samples worked on together.
const PIECE: usize = 32;
/// Bits added to the samples in the filters.
const EXTRA: u32 = 12;

pub struct Shaper {
    /// 0 at 44.1 kHz, 1 at 48 kHz.
    rate: usize,
    /// For the high-pass of every sound, then for the filters of this one.
    past: [Past; 5],
    /// The bass added, out of 1024 at a usual volume, with 6 more bits: less for a while
    /// when there is no room for it.
    boost: i32,
    /// What the volume asks for.
    wanted_boost: i32,
    tuned: Filters,
    sound: u8,
    gain: i32,
    wanted: i32,
    fade: i32,
    last: i32,
}

impl Shaper {
    pub const fn new() -> Self {
        Self {
            rate: 0,
            past: [[0; 4]; 5],
            boost: 0,
            wanted_boost: 0,
            tuned: [OPEN; 4],
            sound: 0,
            gain: 0,
            wanted: 0,
            fade: 0,
            last: 0,
        }
    }

    pub fn reset(&mut self) {
        self.past = [[0; 4]; 5];
        (self.fade, self.last) = (0, 0);
    }

    /// Changes one filter of the third sound.
    pub fn tune(&mut self, place: u8, values: Filter) {
        if let Some(filter) = self.tuned.get_mut(usize::from(place)) {
            *filter = values;
        }
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.rate = usize::from(rate > 46_000);
    }

    pub fn set_sound(&mut self, sound: u8) {
        self.sound = sound;
    }

    /// From 0 to 127, spread over the 17 volumes of the original.
    pub fn set_volume(&mut self, volume: u8) {
        let place = i32::from(volume.min(127)) * 16;
        let (step, rest) = ((place / 127) as usize, place % 127);
        // With more bits, so that changes can be slow.
        let between = |steps: &[i32; 17], bits: u32| {
            (steps[step] << bits) + ((steps[(step + 1).min(16)] - steps[step]) << bits) / 127 * rest
        };
        self.wanted = between(&VOLUMES, 16);
        self.wanted_boost = between(&QUIET_BASS, 6);
    }

    pub fn fade_in(&mut self) {
        self.fade = 0;
        self.gain = self.wanted;
        self.boost = self.most_boost();
    }

    /// What is left between the volume and the most the converter can give, in 1024ths of
    /// the music.
    fn room(&self) -> i32 {
        (1 << 20) / ((self.gain >> 16) + 1) - 1_024
    }

    fn most_boost(&self) -> i32 {
        // The bass boost and the tuned sound say themselves how much they want.
        let wanted = if self.sound == 0 { self.wanted_boost } else { 1_024 << 6 };
        wanted.min((self.room() << 10) / BASS_ADDS[usize::from(self.sound.min(2))] << 6)
    }

    pub fn run(&mut self, samples: &mut [i16]) {
        let filters = match self.sound {
            0 => &sounds::NORMAL[self.rate],
            1 => &sounds::BASS_BOOST[self.rate],
            _ => &self.tuned,
        };
        // Never more than the converter can give: the louder, the less is added.
        let most_boost = self.most_boost();
        let highs = ((self.room() << 10) / HIGHS_ADD).min(1_024);

        for samples in samples.chunks_mut(PIECE) {
            let mut line = [0; PIECE];
            let line = &mut line[..samples.len()];
            line.iter_mut().zip(&*samples).for_each(|(y, sample)| *y = i32::from(*sample) << EXTRA);
            filter(line, &CUTS[self.rate], &mut self.past[4]);
            filter(line, &filters[0], &mut self.past[0]);

            let mut before = [0; PIECE];
            let before = &mut before[..line.len()];
            before.copy_from_slice(line);
            filter(line, &filters[2], &mut self.past[2]);
            filter(line, &filters[3], &mut self.past[3]);
            if highs < 1_024 {
                line.iter_mut().zip(&*before).for_each(|(y, before)| *y = before + part(*y - before, highs, 10));
            }
            before.copy_from_slice(line);
            filter(line, &filters[BASS], &mut self.past[BASS]);

            for ((sample, y), before) in samples.iter_mut().zip(line).zip(before) {
                let full = *before + part(*y - *before, self.boost, 16);
                // The gain follows the wish over about 6 ms: a jump would click.
                self.gain += (self.wanted - self.gain) >> 8;
                let mut out = part(full, self.gain, 26 + EXTRA);
                // The bass gives way in less than 1 ms and comes back in half a second.
                if out.abs() > CEILING {
                    self.boost -= self.boost >> 5;
                } else {
                    let change = most_boost - self.boost;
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

/// Input and output of a filter, one and two samples ago.
type Past = [i32; 4];

fn filter(line: &mut [i32], values: &Filter, past: &mut Past) {
    let [b0, b1, b2, a1, a2] = *values;
    let [mut x1, mut x2, mut y1, mut y2] = *past;
    let product = |a, b| i64::from(a) * i64::from(b);
    for sample in line {
        let x = *sample;
        let sum = product(b0, x) + product(b1, x1) + product(b2, x2) - product(a1, y1) - product(a2, y2);
        (x2, x1, y2, y1) = (x1, x, y1, ((sum + (1 << 28)) >> 29) as i32);
        *sample = y1;
    }
    *past = [x1, x2, y1, y2];
}

fn part(value: i32, factor: i32, bits: u32) -> i32 {
    ((i64::from(value) * i64::from(factor)) >> bits) as i32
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
    fn the_sounds_are_those_that_were_measured() {
        let normal = [(40.0, -21.5), (100.0, 8.2), (125.0, 7.7), (350.0, 0.9), (1_000.0, -0.2), (3_400.0, -4.2), (10_000.0, 9.8)];
        for (hertz, wanted) in normal {
            let found = added(0, 64, hertz, 3_000.0);
            assert!((found - wanted).abs() < 0.5, "{found} dB at {hertz} Hz");
        }
        for (hertz, wanted) in [(100.0, 2.5), (125.0, 4.5), (160.0, 4.6), (1_000.0, 0.2), (3_400.0, 0.0)] {
            let found = added(1, 64, hertz, 3_000.0) - added(0, 64, hertz, 3_000.0);
            assert!((found - wanted).abs() < 0.5, "boost: {found} dB at {hertz} Hz");
        }
    }

    #[test]
    fn the_quieter_the_more_bass() {
        let bass = |volume| added(0, volume, 106.0, 6_000.0) - added(0, volume, 1_000.0, 6_000.0);
        let found = [120, 64, 48, 32].map(bass);
        assert!(found.windows(2).all(|pair| pair[1] > pair[0] + 1.0), "{found:?} dB");
        assert!((3.3..4.7).contains(&(found[3] - found[1])), "{found:?} dB");
    }

    #[test]
    fn a_filter_can_change_while_the_music_plays() {
        let mut shaper = Shaper::new();
        shaper.set_sound(2);
        // Half of everything.
        shaper.tune(0, [1 << 28, 0, 0, 0, 0]);
        shaper.set_volume(80);
        shaper.fade_in();
        let gain = f64::from(shaper.wanted) / f64::from(1 << 26);
        let mut samples: Vec<i16> = (0..88_200).map(|i| ((TAU * f64::from(i) / 44.1).sin() * 20_000.0) as i16).collect();
        samples.chunks_mut(64).for_each(|piece| shaper.run(piece));
        let found = size(&samples[66_150..], 1_000.0) / 20_000.0 / gain;
        assert!((found - 0.5).abs() < 0.01, "{found}");
    }

    #[test]
    fn nothing_asks_for_more_than_there_is() {
        let loud = [
            [(55.0, 16_000.0), (900.0, 16_000.0)],
            [(110.0, 24_000.0), (3_000.0, 8_000.0)],
            [(110.0, 16_000.0), (9_000.0, 10_000.0)],
        ];
        for sound in [0, 1] {
            for volume in [32, 64, 90, 110, 127] {
                for notes in loud {
                    let samples = play(sound, volume, &notes);
                    let cut = samples.iter().filter(|y| y.unsigned_abs() >= 32_767).count();
                    assert!(cut * 500 < samples.len(), "{cut} samples cut, sound {sound}, volume {volume}, {notes:?}");
                }
                // What the cone cannot follow stays under what the original gave at 60 Hz.
                let deep = size(&play(sound, volume, &[(50.0, 30_000.0)]), 50.0);
                assert!(deep < 15_000.0, "{deep} at 50 Hz, sound {sound}, volume {volume}");
            }
        }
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
