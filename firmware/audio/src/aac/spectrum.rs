//! From quantized lines to a spectrum: gains, noise and the relations between two channels.

use super::FRAME;
use super::bands::MAX_BANDS;
use super::channel::{Channel, INTENSITY, INTENSITY_INVERTED, NOISE};
use crate::fixed::{divide, mul32, square_root};
use crate::fixed::table::{power_4_3, round, sqrt};

/// Fractional bits of the lines.
pub const FRACTION: i32 = 2;
/// The largest line, twice what the loudest sound needs: only damaged streams reach it.
pub const LIMIT: i32 = 1 << 29;

/// In quarters of a power of two.
const HALF: i32 = -4;

/// The relation between the channels of a pair, band by band.
pub struct Relation {
    /// The bands that hold the middle and the side.
    pub middle_side: [bool; MAX_BANDS],
    /// Whether these were sent one by one: then they also invert the intensity.
    pub one_by_one: bool,
}

/// A channel by itself, `quarters` of a power of two above its level.
pub fn render_single(channel: &Channel, quarters: i32, spectrum: &mut [i32; FRAME], seed: &mut u32) {
    for (window, band) in bands(channel) {
        let index = channel.layout.index(window, band);
        render(channel, index, quarters, &mut spectrum[channel.layout.lines(window, band)], seed);
    }
}

/// The spectra of a pair, at half their level so that their sum is the mono mix. With `mix`, that sum
/// is made at once in the first one, and the second one is left with nothing useful.
pub fn render_pair(
    channels: [&Channel; 2],
    relation: &Relation,
    mix: bool,
    spectra: &mut [[i32; FRAME]; 2],
    seed: &mut u32,
) {
    let [left, right] = channels;
    let [left_spectrum, right_spectrum] = spectra;
    if left.layout.windows() != right.layout.windows() {
        render_single(left, HALF, left_spectrum, seed);
        render_single(right, HALF, right_spectrum, seed);
        return;
    }
    let widest = if left.layout.bands > right.layout.bands { left } else { right };
    for (window, band) in bands(widest) {
        let lines = widest.layout.lines(window, band);
        let (left_lines, right_lines) = (&mut left_spectrum[lines.clone()], &mut right_spectrum[lines]);
        let book = |channel: &Channel| {
            let index = channel.layout.index(window, band);
            if band < channel.layout.bands { (channel.books[index], index) } else { (0, 0) }
        };
        let ((left_book, left_index), (right_book, right_index)) = (book(left), book(right));
        let middle_side = relation.middle_side.get(left_index) == Some(&true);
        let transformed = middle_side && left_book < NOISE && right_book < NOISE;

        if transformed && mix {
            if left_book > 0 {
                render(left, left_index, 0, left_lines, seed);
            }
            continue;
        }
        let intensity = matches!(right_book, INTENSITY_INVERTED | INTENSITY);
        if intensity {
            right_lines.copy_from_slice(left_lines);
        }
        let left_seed = *seed;
        if left_book > 0 {
            render(left, left_index, HALF, left_lines, seed);
        }
        // Noise that the channels share is the same on both sides.
        if left_book == NOISE && (middle_side || intensity) {
            *seed = left_seed;
        }
        if intensity {
            // From the quantized lines: the gain can be large, and would show their rounding.
            render(left, left_index, HALF + right.gains[right_index] as i32, right_lines, seed);
            if (right_book == INTENSITY_INVERTED) != (middle_side && relation.one_by_one) {
                right_lines.iter_mut().for_each(|line| *line = -*line);
            }
        } else if right_book > 0 {
            render(right, right_index, HALF, right_lines, seed);
        }
        if mix {
            if right_book > 0 {
                left_lines.iter_mut().zip(right_lines).for_each(|(left, right)| *left += *right);
            }
        } else if transformed {
            for (left, right) in left_lines.iter_mut().zip(right_lines) {
                (*left, *right) = (*left + *right, *left - *right);
            }
        }
    }
}

fn bands(channel: &Channel) -> impl Iterator<Item = (usize, usize)> {
    let bands = channel.layout.bands;
    (0..channel.layout.windows()).flat_map(move |window| (0..bands).map(move |band| (window, band)))
}

/// Gives a band its level, `quarters` of a power of two above its own gain.
fn render(channel: &Channel, index: usize, quarters: i32, lines: &mut [i32], seed: &mut u32) {
    let gain = channel.gains[index] as i32 + quarters;
    match channel.books[index] {
        0 | INTENSITY_INVERTED | INTENSITY => {}
        NOISE => fill_with_noise(lines, gain, seed),
        _ => dequantize(lines, gain),
    }
}

/// A gain in quarters of a power of two.
#[derive(Clone, Copy)]
struct Gain {
    /// With 30 fractional bits.
    mantissa: i32,
    /// To the right.
    shift: i32,
}

const FRACTION_OF_POWERS: i32 = 20;

impl Gain {
    /// For numbers with this many fractional bits.
    fn new(quarters: i32, fraction: i32) -> Self {
        Self {
            mantissa: QUARTERS[(quarters & 3) as usize],
            // A product keeps the 32 highest bits out of 64.
            shift: fraction + 30 - 32 - FRACTION - (quarters >> 2),
        }
    }

    #[inline(always)]
    fn apply(&self, value: i32) -> i32 {
        shift_right(mul32(value, self.mantissa), self.shift)
    }
}

/// Saturates at `LIMIT` when the shift is to the left.
#[inline(always)]
fn shift_right(value: i32, shift: i32) -> i32 {
    if shift >= 0 {
        value >> shift.min(31)
    } else {
        let shift = (-shift).min(29);
        value.clamp(-LIMIT >> shift, LIMIT >> shift) << shift
    }
}

/// `2^(n/4)`, with 30 fractional bits.
static QUARTERS: [i32; 4] = {
    let half = sqrt(2.0);
    let quarter = sqrt(half);
    let one = (1 << 30) as f64;
    [1 << 30, round(quarter * one) as i32, round(half * one) as i32, round(half * quarter * one) as i32]
};

/// `n^(4/3)`: beyond 128, two values more to interpolate.
static POWERS: [i32; 130] = {
    let mut powers = [0; 130];
    let mut n = 0;
    while n < powers.len() {
        powers[n] = round(power_4_3(n as u32) * (1 << FRACTION_OF_POWERS) as f64) as i32;
        n += 1;
    }
    powers
};

fn dequantize(lines: &mut [i32], gain: i32) {
    let gain = Gain::new(gain, FRACTION_OF_POWERS);
    for line in lines {
        let size = line.unsigned_abs() as usize;
        if size == 0 {
            continue;
        }
        let level = match POWERS.get(size) {
            Some(power) if size < 128 => gain.apply(*power),
            _ => {
                let (power, exponent) = large_power(size);
                Gain { shift: gain.shift - exponent, ..gain }.apply(power)
            }
        };
        *line = if *line < 0 { -level } else { level };
    }
}

/// `n^(4/3)` for `n` from 128 to 8191, and the power of two to multiply it by. A parabola through
/// the table is right to 5 parts in a million.
fn large_power(n: usize) -> (i32, i32) {
    let (bits, exponent) = if n < 1024 { (3, 4) } else { (6, 8) };
    let (index, part) = (n >> bits, (n & ((1 << bits) - 1)) as i32);
    let [before, at, after] = [index - 1, index, index + 1].map(|i| POWERS.get(i).copied().unwrap_or(0));
    let bend = after - 2 * at + before;
    let power = at + (((after - at) * part) >> bits) - ((bend * (part * ((1 << bits) - part))) >> (2 * bits + 1));
    (power, exponent)
}

/// Noise of a given energy: the sum of the squares of the lines is the square of the gain.
fn fill_with_noise(lines: &mut [i32], gain: i32, seed: &mut u32) {
    let mut energy = 0u64;
    for line in lines.iter_mut() {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *line = *seed as i32 >> 16;
        energy += (*line * *line) as u64;
    }
    // Four lines that are all close to zero stay lower than they should.
    let norm = square_root(energy).max(1 << 14);
    let gain = Gain::new(gain, 29);
    let mantissa = divide((gain.mantissa as u64) << 14, norm) as i32;
    for line in lines {
        *line = shift_right(mul32(*line << 15, mantissa), gain.shift);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_has_the_energy_it_was_given() {
        let mut seed = 0;
        for (gain, width) in [(20, 4), (40, 32), (60, 96), (90, 16)] {
            let exact = 2f64.powf(gain as f64 / 4.0 + FRACTION as f64);
            let mut lines = vec![0; width];
            fill_with_noise(&mut lines, gain, &mut seed);
            let level = lines.iter().map(|line| (*line as f64).powi(2)).sum::<f64>().sqrt();
            assert!((level / exact - 1.0).abs() < 0.02, "{width} lines: {level} instead of {exact}");
            assert!(lines.iter().any(|line| *line > 0) && lines.iter().any(|line| *line < 0));
        }
    }

    /// A band of noise in both channels, at the same level.
    fn noisy_pair(middle_side: bool) -> [[i32; FRAME]; 2] {
        let mut channel = Channel::EMPTY;
        channel.layout.bands = 1;
        channel.layout.starts = &[0, 32];
        channel.books[0] = NOISE;
        channel.gains[0] = 40;
        let relation = Relation { middle_side: [middle_side; MAX_BANDS], one_by_one: true };
        let mut spectra = [[0; FRAME]; 2];
        render_pair([&channel, &channel], &relation, false, &mut spectra, &mut 0);
        spectra
    }

    #[test]
    fn channels_share_their_noise_when_told_to() {
        let [left, right] = noisy_pair(true);
        assert_eq!(left, right);
        let [left, right] = noisy_pair(false);
        assert_ne!(left, right);
    }

    #[test]
    fn large_powers_are_right() {
        for n in 128..8192 {
            let (power, exponent) = large_power(n);
            let exact = (n as f64).powf(4.0 / 3.0) * 2f64.powi(FRACTION_OF_POWERS - exponent);
            assert!((power as f64 / exact - 1.0).abs() < 6e-6, "{n}: {power} instead of {exact}");
        }
    }
}
