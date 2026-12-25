//! Volume, and what protects the speaker: without a bass cut a 3 inch driver moves too
//! far on notes it cannot play. The original firmware cuts there too.

/// 0.7 dB under the most the converter can give.
const CEILING: i32 = 30_400;

/// The most the deepest notes may ask of the driver, whose cone they move the most: at its
/// loudest the original went to 21,000 at 70 Hz and 15,000 at 60 Hz.
const DEEPEST: i32 = 17_000;

/// Volumes of the original firmware, tuned for this speaker, out of 1024. The last one
/// leaves 0.7 dB of margin.
const VOLUMES: [i32; 17] = [0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950];

/// A filter of the second order: b0, b1, b2, a1 and a2, out of 2^29.
pub type Filter = [i32; 5];

/// Lets everything through.
const OPEN: Filter = [1 << 29, 0, 0, 0, 0];

/// What depends on the rate.
struct Rate {
    /// High-passes at 80 and 65 Hz.
    cuts: [Filter; 2],
    /// 170 Hz, second order, out of 2^20.
    bass: i32,
    /// 3 kHz, first order, out of 2^16.
    treble: i32,
}

static CD: Rate = Rate {
    cuts: [
        [532_563_022, -1_065_126_044, 532_563_022, -1_065_091_476, 528_289_699],
        [533_771_176, -1_067_542_351, 533_771_176, -1_067_519_480, 530_694_311],
    ],
    bass: 25_387,
    treble: 22_787,
};
static VIDEO: Rate = Rate {
    cuts: [
        [532_916_482, -1_065_832_963, 532_916_482, -1_065_803_836, 528_991_179],
        [534_025_960, -1_068_051_919, 534_025_960, -1_068_032_651, 531_200_276],
    ],
    bass: 23_296,
    treble: 21_256,
};

pub const FILTERS: usize = 4;

struct Sound {
    /// Added to the music at most, out of 1024. The bass is late by half a turn above
    /// 170 Hz: it also takes 2 to 3 dB away around 370 Hz, where a small box sounds hollow.
    bass: i32,
    treble: i32,
    is_deep: bool,
    /// The first ones are used, the others let everything through.
    used: usize,
    filters: [Filter; FILTERS],
}

static NORMAL: Sound = PLAIN;
/// As much as the driver gives without blowing: +4.5 dB at 72 Hz, and nothing for the
/// notes under 50 Hz, which move a lot of air and are hardly heard.
static BASS_BOOST: Sound =
    Sound { is_deep: true, used: 1, filters: [[538_466_164, -1_068_985_435, 530_575_474, -1_068_985_435, 532_170_727], OPEN, OPEN, OPEN], ..PLAIN };
const PLAIN: Sound = Sound { bass: 2_200, treble: 390, is_deep: false, used: 0, filters: [OPEN; FILTERS] };

/// Steps of the gain, from silence to its value: 512 samples, 12 ms.
const FADE: i32 = 512;
/// Samples worked on together.
const PIECE: usize = 32;
/// Bits added to the samples in the filters.
const EXTRA: u32 = 12;

pub struct Shaper {
    rate: &'static Rate,
    past: [Past; 1 + FILTERS],
    /// The bass and its speed of change, and all but the treble.
    bass: i32,
    slope: i32,
    dull: i32,
    /// The bass added, out of 65536: less for a while when there is no room for it.
    boost: i32,
    /// How much of the filters is heard, in the same way.
    share: i32,
    tuned: Sound,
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
            past: [[0; 4]; 1 + FILTERS],
            bass: 0,
            slope: 0,
            dull: 0,
            boost: 0,
            share: 0,
            tuned: PLAIN,
            sound: 0,
            gain: 0,
            wanted: 0,
            fade: 0,
            last: 0,
        }
    }

    pub fn reset(&mut self) {
        self.past = [[0; 4]; 1 + FILTERS];
        (self.bass, self.slope, self.dull) = (0, 0, 0);
        (self.boost, self.share) = (0, 0);
        (self.fade, self.last) = (0, 0);
    }

    /// Changes one filter of the third sound, or its bass and treble after the last one.
    pub fn tune(&mut self, place: u8, values: Filter) {
        match self.tuned.filters.get_mut(usize::from(place)) {
            Some(filter) => {
                *filter = values;
                self.tuned.used = self.tuned.used.max(usize::from(place) + 1);
            }
            None => (self.tuned.bass, self.tuned.treble) = (values[0].clamp(0, 4_096), values[1].clamp(0, 1_024)),
        }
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
        let sound = [&NORMAL, &BASS_BOOST, &self.tuned][usize::from(self.sound.min(2))];
        let volume = self.gain >> 16;
        // Never more than the converter can give: the louder, the less is added.
        let room = (1 << 20) / (volume + 1) - 1_024;
        let (most, treble) = (sound.bass.min(room) << 6, sound.treble.min(room));
        let most_share = room.min(1_024) << 6;
        // Up to step 12 of 16 the driver has some depth left to give.
        let cut = usize::from(sound.is_deep && volume <= 400);
        let deepest = if sound.is_deep { DEEPEST } else { i32::MAX };

        for samples in samples.chunks_mut(PIECE) {
            let mut line = [0; PIECE];
            let line = &mut line[..samples.len()];
            line.iter_mut().zip(&*samples).for_each(|(y, sample)| *y = i32::from(*sample) << EXTRA);
            let (first, others) = self.past.split_at_mut(1);
            filter(line, &rate.cuts[cut], &mut first[0]);
            let mut plain = [0; PIECE];
            if sound.used > 0 {
                plain[..line.len()].copy_from_slice(line);
            }
            for (values, past) in sound.filters[..sound.used].iter().zip(others) {
                filter(line, values, past);
            }
            for ((sample, y), plain) in samples.iter_mut().zip(line).zip(plain) {
                let y = if sound.used > 0 { plain + part(*y - plain, self.share, 16) } else { *y };
                self.bass += part(self.slope, rate.bass, 20);
                // 1.41 times the slope: as flat as possible.
                let push = y - self.bass - self.slope - (self.slope >> 2) - (self.slope >> 3) - (self.slope >> 5);
                self.slope += part(push, rate.bass, 20);
                self.dull += part(y - self.dull, rate.treble, 16);
                let added = part(self.bass, self.boost, 16);
                let full = y + part(y - self.dull, treble, 10) + added;

                // The gain follows the wish over about 6 ms: a jump would click.
                self.gain += (self.wanted - self.gain) >> 8;
                let mut out = part(full, self.gain, 26 + EXTRA);
                // The bass gives way in less than 1 ms and comes back in half a second.
                if out.abs() > CEILING || part(self.bass + added, self.gain, 26 + EXTRA).abs() > deepest {
                    self.boost -= self.boost >> 5;
                    self.share -= self.share >> 5;
                } else {
                    approach(&mut self.boost, most);
                    approach(&mut self.share, most_share);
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
    fn the_bass_boost_rises_the_bass_alone_when_there_is_room() {
        let more = |volume, hertz| added(1, volume, hertz, 3_000.0) - added(0, volume, hertz, 3_000.0);
        for (hertz, wanted) in [(60.0, 7.5), (80.0, 6.8), (100.0, 4.8), (200.0, 1.1), (1_000.0, 0.0)] {
            assert!((more(50, hertz) - wanted).abs() < 0.5, "{} dB at {hertz} Hz", more(50, hertz));
        }
        // At the top the driver has nothing left to give.
        assert!(more(127, 60.0).abs() < 0.5, "{} dB", more(127, 60.0));
    }

    #[test]
    fn a_filter_can_change_while_the_music_plays() {
        let mut shaper = Shaper::new();
        shaper.set_sound(2);
        // Half of everything, and nothing added.
        shaper.tune(0, [1 << 28, 0, 0, 0, 0]);
        shaper.tune(1, OPEN);
        shaper.tune(4, [0; 5]);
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
        for sound in 0..3 {
            for volume in [40, 64, 90, 110, 127] {
                for notes in [[(55.0, 16_000.0), (900.0, 16_000.0)], [(90.0, 24_000.0), (3_000.0, 8_000.0)]] {
                    let samples = play(sound, volume, &notes);
                    let cut = samples.iter().filter(|y| y.unsigned_abs() >= 32_767).count();
                    assert!(cut * 500 < samples.len(), "{cut} samples cut, sound {sound}, volume {volume}, {notes:?}");
                }
                if sound == 1 && volume < 100 {
                    let deep = size(&play(sound, volume, &[(60.0, 30_000.0)]), 60.0);
                    assert!(deep < 18_500.0, "{deep} at 60 Hz, sound {sound}, volume {volume}");
                }
            }
        }
        // At the top little is added, as in the original.
        assert!(added(0, 127, 150.0, 3_000.0) < 1.5, "{} dB", added(0, 127, 150.0, 3_000.0));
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
