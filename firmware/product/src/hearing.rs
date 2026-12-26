//! What the screen understands of the music: ten columns, and the beat.

use crate::beat::Follower;
use crate::scenes::Levels;

const BANDS: usize = 10;

/// How loud each octave is, the lowest first, in steps of 3/8 dB; nothing where it is not known.
pub type Loudness = [Option<u16>; BANDS];

pub struct Hearing {
    loudness: [i32; BANDS],
    /// What each band is over some seconds, in 256ths of a step.
    usual: [i32; BANDS],
    /// How far from it they go, as much.
    spread: i32,
    levels: [u8; BANDS],
    /// Pictures with music so far: the first ones count more.
    age: i32,
    beat: Follower,
}

/// Under this, about -66 dB, a band is silent.
const SILENT: i32 = 16 * 7;
/// Where a band stands when it is as loud as usual.
const MIDDLE: i32 = 4;
/// What makes one more dot, in 256ths of a step: from 1.1 dB for music that hardly moves to
/// 3.4 dB for music that jumps.
const LEAST_DOT: i32 = 3 * 256;
const MOST_DOT: i32 = 9 * 256;
/// The usual loudness follows the music over this many pictures, 8 seconds.
const MEMORY: i32 = 200;

impl Hearing {
    pub const fn new() -> Self {
        Self {
            loudness: [SILENT; BANDS],
            usual: [0; BANDS],
            spread: 6 * 512,
            levels: [0; BANDS],
            age: 0,
            beat: Follower::new(),
        }
    }

    /// To call for each picture. Returns the columns, from 0 to 10, which rise at once and fall
    /// one step at a time, and whether a beat falls now.
    #[inline(never)]
    pub fn hear(&mut self, loudness: &Loudness) -> (Levels, bool) {
        /// Drums are in the bass, but not under what the box can play.
        const WEIGHTS: [u8; BANDS] = [0, 2, 2, 2, 1, 1, 1, 1, 1, 1];
        let mut rise = 0;
        let mut has_music = false;
        for i in 0..BANDS {
            let now = loudness[i].map_or(self.loudness[i], i32::from).max(SILENT);
            rise += (now - self.loudness[i]).max(0) * i32::from(WEIGHTS[i]);
            has_music |= now > SILENT;
            self.loudness[i] = now;
        }
        let mut everywhere = 0;
        if has_music {
            self.age = (self.age + 1).min(MEMORY);
            let mut far = 0;
            for i in 0..BANDS {
                let more = self.loudness[i] * 256 - self.usual[i];
                far += more.abs();
                self.usual[i] += more / self.age;
                everywhere += self.usual[i];
            }
            self.spread += (far / BANDS as i32 - self.spread) / MEMORY;
        }
        let dot = (self.spread / 2).clamp(LEAST_DOT, MOST_DOT);
        for i in 0..BANDS {
            // A band that is weaker than the others keeps some of it.
            let usual = (3 * self.usual[i] + everywhere / BANDS as i32) / 4;
            let is_heard = self.loudness[i] > SILENT;
            let height = MIDDLE + (self.loudness[i] * 256 - usual).div_euclid(dot);
            let height = if is_heard { height.clamp(0, BANDS as i32) as u8 } else { 0 };
            self.levels[i] = height.max(self.levels[i].saturating_sub(1));
        }
        let is_beat = self.beat.follow(rise as u32);
        (self.levels, is_beat && has_music)
    }
}

impl Default for Hearing {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    const PICTURE: usize = 1_764;

    struct Heard {
        levels: Levels,
        has_beat: bool,
    }

    fn hear(sound: impl Fn(f64) -> f64, seconds: usize) -> Vec<Heard> {
        let samples: Vec<i16> = (0..seconds * 44_100).map(|i| (sound(i as f64 / 44_100.0) * 20_000.0) as i16).collect();
        let (mut analyser, mut hearing) = (player::Analyser::new(), Hearing::new());
        let hear = |picture: &[i16]| {
            analyser.run(picture);
            let (levels, has_beat) = hearing.hear(&analyser.loudness());
            Heard { levels, has_beat }
        };
        samples.chunks_exact(PICTURE).map(hear).collect()
    }

    /// The same at each run, between -1 and 1.
    fn hiss(t: f64) -> f64 {
        (t * 91_234.5).sin().mul_add(43_758.5, 0.0).fract()
    }

    #[test]
    fn a_louder_note_lights_its_own_column() {
        for (hertz, column) in [(60.0, 1), (500.0, 4), (2_000.0, 6), (8_000.0, 8)] {
            let heard = hear(|t| 0.02 * hiss(t) + if t < 3.0 { 0.0 } else { 0.8 * (TAU * hertz * t).sin() }, 4);
            let levels = heard[80].levels;
            assert_eq!(levels[column], 10, "{hertz} Hz: {levels:?}");
        }
    }

    #[test]
    fn steady_music_stands_in_the_middle_however_loud() {
        for volume in [0.05, 0.9] {
            let heard = hear(|t| volume * hiss(t), 6);
            for hearing in &heard[100..] {
                assert!(hearing.levels[5..].iter().all(|level| (2..=8).contains(level)), "{volume}: {:?}", hearing.levels);
            }
        }
    }

    #[test]
    fn silence_is_dark_and_columns_fall_step_by_step() {
        assert!(hear(|t| 0.000_1 * hiss(t), 4).iter().all(|heard| heard.levels == [0; BANDS] && !heard.has_beat));
        let heard = hear(|t| if t < 2.0 { hiss(t) } else { 0.0 }, 4);
        assert_eq!(heard[99].levels, [0; BANDS]);
        for pair in heard[50..].windows(2) {
            assert!((0..BANDS).all(|band| pair[0].levels[band] <= pair[1].levels[band] + 1));
        }
    }

    #[test]
    fn it_beats_with_the_drum_even_where_one_is_missing() {
        for tempo in [90.0, 128.0, 174.0] {
            let length = 60.0 / tempo;
            let drum = |t: f64| {
                let is_missing = (t / length) as u32 % 8 == 5;
                let age = t % length;
                0.02 * hiss(t) + if is_missing { 0.0 } else { 0.8 * (-age * 20.0).exp() * (TAU * 60.0 * age).sin() }
            };
            let beats: Vec<f64> = hear(drum, 30).iter().enumerate().filter(|(_, hearing)| hearing.has_beat)
                .map(|(i, _)| (i + 1) as f64 * 0.04).filter(|t| *t > 10.0).collect();
            // A fast one may be counted by two.
            let expected = 20.0 / length;
            let ratio = beats.len() as f64 / expected;
            assert!((ratio - 1.0).abs() < 0.06 || (ratio - 0.5).abs() < 0.03, "{tempo}: {ratio}");
            let late = beats.iter().filter(|t| **t % length > 0.1 && **t % length < length - 0.06).count();
            assert!(late * 10 <= beats.len(), "{tempo}: {late} of {} are late: {:?}", beats.len(), beats.iter().map(|t| ((t % length) * 1e3) as i32).collect::<Vec<_>>());
        }
        assert!(hear(|t| 0.3 * (TAU * 440.0 * t).sin(), 10).iter().all(|hearing| !hearing.has_beat), "a held note");
    }
}
