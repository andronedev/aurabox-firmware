//! How loud the music is in ten octaves, for the screen.

const BANDS: usize = 10;

/// Splits a sound in two halves, one step of the 5/3 wavelet: what an odd sample differs from
/// its neighbours is the upper octave; the even ones, smoothed, go on to the next band.
#[derive(Clone, Copy)]
struct Band {
    even: i32,
    odd: Option<i32>,
    detail: i32,
    sum: u32,
    count: u32,
}

impl Band {
    const NEW: Self = Self { even: 0, odd: None, detail: 0, sum: 0, count: 0 };

    #[inline]
    fn split(&mut self, value: i32) -> Option<i32> {
        let Some(odd) = self.odd.take() else {
            self.odd = Some(value);
            return None;
        };
        let detail = odd - ((self.even + value) >> 1);
        let smooth = self.even + ((self.detail + detail) >> 2);
        (self.even, self.detail) = (value, detail);
        self.sum = self.sum.saturating_add(detail.unsigned_abs());
        self.count += 1;
        Some(smooth)
    }

    /// The mean since the last call, in steps of 3/8 dB. The lowest bands have a sample only
    /// now and then.
    fn loudness(&mut self) -> Option<u16> {
        let mean = self.sum.checked_div(self.count)?;
        (self.sum, self.count) = (0, 0);
        Some(sixteenths(mean))
    }
}

/// Finer than the samples, which the lowest bands divide many times.
const FINE: u32 = 2;

pub struct Analyser {
    bands: [Band; BANDS],
}

impl Analyser {
    pub const fn new() -> Self {
        Self { bands: [Band::NEW; BANDS] }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn run(&mut self, samples: &[i16]) {
        for sample in samples {
            let mut value = i32::from(*sample) << FINE;
            for band in self.bands.iter_mut().rev() {
                let Some(smooth) = band.split(value) else { break };
                value = smooth;
            }
        }
    }

    /// Since the last call, the lowest octave first, in steps of 3/8 dB: 288 is the loudest.
    /// Nothing for a band that had no sample.
    pub fn loudness(&mut self) -> [Option<u16>; BANDS] {
        let mut loudness = [None; BANDS];
        for (loudness, band) in loudness.iter_mut().zip(&mut self.bands) {
            *loudness = band.loudness();
        }
        loudness
    }
}

impl Default for Analyser {
    fn default() -> Self {
        Self::new()
    }
}

/// Sixteen times the logarithm in base 2, the fraction as a straight line.
fn sixteenths(value: u32) -> u16 {
    let Some(log) = value.checked_ilog2() else { return 0 };
    16 * log as u16 + ((u64::from(value) << 4 >> log) as u16 & 15)
}
