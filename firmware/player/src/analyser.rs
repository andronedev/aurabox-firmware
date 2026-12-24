//! Ten bands for the ten columns of the screen, one octave each.

const BANDS: usize = 10;

/// Splits the sound in two halves again and again (Haar): the difference of two
/// neighbours is the upper octave, their mean goes on to the next band.
pub struct Analyser {
    waiting: [Option<i32>; BANDS],
    sums: [u32; BANDS],
    counts: [u32; BANDS],
    levels: [u8; BANDS],
    /// The loudest band of late, in steps of 3 dB: quiet music fills the screen too.
    top: i32,
}

/// Music weakens towards the treble; this makes the columns even.
const TILT: [i32; BANDS] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3];
/// Below this the music is silence and is not amplified.
const LOWEST_TOP: i32 = 20;

impl Analyser {
    pub const fn new() -> Self {
        Self { waiting: [None; BANDS], sums: [0; BANDS], counts: [0; BANDS], levels: [0; BANDS], top: LOWEST_TOP }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn run(&mut self, samples: &[i16]) {
        for sample in samples {
            let mut value = i32::from(*sample);
            for band in (0..BANDS).rev() {
                let Some(before) = self.waiting[band].take() else {
                    self.waiting[band] = Some(value);
                    break;
                };
                self.sums[band] += before.abs_diff(value);
                self.counts[band] += 1;
                value = (before + value) >> 1;
            }
        }
    }

    /// From 0 to 10 for each band. To call for each picture: columns rise at once and
    /// fall one step at a time.
    pub fn levels(&mut self) -> [u8; BANDS] {
        let mut loudness = [i32::MIN; BANDS];
        for band in 0..BANDS {
            if self.counts[band] > 0 {
                let mean = self.sums[band] / self.counts[band];
                loudness[band] = half_octaves(mean) + TILT[band];
                self.sums[band] = 0;
                self.counts[band] = 0;
            }
        }
        let loudest = loudness.into_iter().max().unwrap_or(LOWEST_TOP);
        self.top = loudest.max(self.top - 1).max(LOWEST_TOP);
        for (level, loudness) in self.levels.iter_mut().zip(loudness) {
            let height = loudness.saturating_sub(self.top - BANDS as i32).clamp(0, BANDS as i32) as u8;
            *level = height.max(level.saturating_sub(1));
        }
        self.levels
    }
}

impl Default for Analyser {
    fn default() -> Self {
        Self::new()
    }
}

/// Twice the logarithm in base 2, rounded down: steps of 3 dB.
fn half_octaves(value: u32) -> i32 {
    let Some(log) = value.checked_ilog2() else { return 0 };
    let is_upper_half = value * value.min(0xFFFF) >= 2 << (2 * log);
    2 * log as i32 + i32::from(is_upper_half)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    #[test]
    fn a_note_lights_its_own_column() {
        for (hertz, column) in [(60.0, 1), (500.0, 4), (2_000.0, 6), (8_000.0, 8)] {
            let mut analyser = Analyser::new();
            let note: Vec<i16> =
                (0..4_410).map(|i| ((TAU * hertz * f64::from(i) / 44_100.0).sin() * 20_000.0) as i16).collect();
            analyser.run(&note);
            let levels = analyser.levels();
            let highest = (0..BANDS).max_by_key(|band| (levels[*band], *band == column)).expect("ten bands");
            assert_eq!(highest, column, "{hertz} Hz: {levels:?}");
        }
    }

    #[test]
    fn silence_is_dark_and_columns_fall_step_by_step() {
        let mut analyser = Analyser::new();
        analyser.run(&[3, -3, 2, 0].repeat(1_000));
        assert_eq!(analyser.levels(), [0; BANDS]);
        analyser.run(&[20_000, -20_000].repeat(1_000));
        assert_eq!(analyser.levels()[9], 10);
        analyser.run(&[0; 2_000]);
        assert_eq!(analyser.levels()[9], 9);
    }
}
