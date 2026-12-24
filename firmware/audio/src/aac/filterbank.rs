//! From spectra to samples: the inverse MDCT, its windows and the overlap between frames.
//!
//! An MDCT is a DCT-IV of as many points as there are lines, unfolded. The DCT-IV is a complex FFT
//! of half that size between two rotations, all in the memory of the spectrum.

use core::f64::consts::PI;

use super::FRAME;
use super::spectrum::FRACTION;
use crate::fixed::table::{cos, q15, sin, sqrt};
use crate::fixed::{mul_add16, mul16, saturate16};

const SHORT: usize = FRAME / 8;
/// The flat part on each side of a short slope in a long window.
const FLAT: usize = (FRAME - SHORT) / 2;
/// Fractional bits of the overlap.
const OVERLAP_FRACTION: i32 = 4;

/// `window_sequence`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sequence {
    Long,
    /// A long window that ends as a short one.
    Start,
    /// Eight short windows.
    Short,
    /// A long window that starts as a short one.
    Stop,
}

/// `window_shape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Sine,
    KaiserBessel,
}

pub struct Filterbank {
    /// The mix of the second halves of the last windows.
    overlap: [i32; FRAME],
}

impl Filterbank {
    pub const fn new() -> Self {
        Self { overlap: [0; FRAME] }
    }

    pub fn reset(&mut self) {
        self.overlap.fill(0);
    }

    /// Adds a channel to the frame. Its spectrum is replaced by its share of the next overlap.
    /// `last` is the shape of the window before, whose slope this one starts with.
    pub fn add(&mut self, spectrum: &mut [i32; FRAME], sequence: Sequence, last: Shape, shape: Shape) {
        let headroom = headroom(spectrum);
        if sequence == Sequence::Short {
            self.add_short(spectrum, last, shape, headroom);
            return;
        }
        let rise = if sequence == Sequence::Stop { Slope::Short(last.short()) } else { Slope::Long(last.long()) };
        let fall = if sequence == Sequence::Start { Slope::Short(shape.short()) } else { Slope::Long(shape.long()) };
        transform(spectrum, Shape::Sine.long(), headroom);
        // 1024 lines divide by 2^10 and the multiplications by 2^3.
        let shift = (FRACTION - 3 + 10 - OVERLAP_FRACTION - headroom as i32).max(0);
        for near in 0..FRAME / 4 {
            // Four lines make eight samples, half of them in the place of the lines.
            let far = FRAME / 2 - 1 - near;
            let (near_mirror, far_mirror) = (FRAME - 1 - near, FRAME - 1 - far);
            let [near_first, far_first] = [spectrum[far_mirror], spectrum[near_mirror]];
            let [near_second, far_second] = [-spectrum[far], -spectrum[near]];
            for (n, mirror, first, second) in
                [(near, near_mirror, near_first, near_second), (far, far_mirror, far_first, far_second)]
            {
                let (low, high) = rise.at(n);
                self.overlap[n] += mul16(first, low) >> shift;
                self.overlap[mirror] -= mul16(first, high) >> shift;
                let (low, high) = fall.at(n);
                spectrum[n] = mul16(second, high) >> shift;
                spectrum[mirror] = mul16(second, low) >> shift;
            }
        }
    }

    fn add_short(&mut self, spectrum: &mut [i32; FRAME], last: Shape, shape: Shape, headroom: u32) {
        // 128 lines divide by 2^7.
        let shift = (FRACTION - 3 + 7 - OVERLAP_FRACTION - headroom as i32).max(0);
        for window in 0..8 {
            // By the time samples come in place of lines, those lines have been read.
            let mut lines = [0; SHORT];
            let place = &mut spectrum[window * SHORT..][..SHORT];
            lines.copy_from_slice(place);
            place.fill(0);
            transform(&mut lines, Shape::Sine.short(), headroom);

            let start = FLAT + window * SHORT;
            let mut add = |n: usize, sample: i32| {
                let n = start + n;
                *if n < FRAME { &mut self.overlap[n] } else { &mut spectrum[n - FRAME] } += sample >> shift;
            };
            let rise = if window == 0 { last.short() } else { shape.short() };
            let fall = shape.short();
            for n in 0..SHORT / 2 {
                let (first, second) = (lines[SHORT / 2 + n], -lines[SHORT / 2 - 1 - n]);
                add(n, mul16(first, rise[n]));
                add(SHORT - 1 - n, -mul16(first, rise[SHORT - 1 - n]));
                add(SHORT + n, mul16(second, fall[SHORT - 1 - n]));
                add(2 * SHORT - 1 - n, mul16(second, fall[n]));
            }
        }
    }

    /// Ends the frame, once every channel is in, with what `add` has left in their spectra.
    pub fn finish(&mut self, spectra: &[[i32; FRAME]], out: &mut [i16; FRAME]) {
        for (out, overlap) in out.iter_mut().zip(&self.overlap) {
            *out = saturate16((overlap + (1 << (OVERLAP_FRACTION - 1))) >> OVERLAP_FRACTION);
        }
        let [first, others @ ..] = spectra else { return };
        self.overlap = *first;
        for spectrum in others {
            self.overlap.iter_mut().zip(spectrum).for_each(|(overlap, sample)| *overlap += sample);
        }
    }
}

/// How much to shift the lines to the right so that no sum of them can overflow, whatever they are.
fn headroom(spectrum: &[i32; FRAME]) -> u32 {
    let sum: u32 = spectrum.iter().map(|line| line.unsigned_abs() >> 10).sum();
    // The sum of all lines has to stay below 2^30.
    12u32.saturating_sub(sum.leading_zeros())
}

/// One side of a long window: `at` gives a sample of its lower half, then the one that mirrors it.
enum Slope {
    Long(&'static [i16; FRAME]),
    Short(&'static [i16; SHORT]),
}

impl Slope {
    #[inline(always)]
    fn at(&self, n: usize) -> (i16, i16) {
        match self {
            Self::Long(window) => (window[n], window[FRAME - 1 - n]),
            Self::Short(_) if n < FLAT => (0, i16::MAX),
            Self::Short(window) => (window[n - FLAT], window[SHORT - 1 - (n - FLAT)]),
        }
    }
}

impl Shape {
    fn long(self) -> &'static [i16; FRAME] {
        match self {
            Self::Sine => &SINE_LONG,
            Self::KaiserBessel => &KAISER_LONG,
        }
    }

    fn short(self) -> &'static [i16; SHORT] {
        match self {
            Self::Sine => &SINE_SHORT,
            Self::KaiserBessel => &KAISER_SHORT,
        }
    }
}

static SINE_LONG: [i16; FRAME] = sine();
static SINE_SHORT: [i16; SHORT] = sine();
static KAISER_LONG: [i16; FRAME] = kaiser_bessel(4.0);
static KAISER_SHORT: [i16; SHORT] = kaiser_bessel(6.0);

const fn sine<const N: usize>() -> [i16; N] {
    let mut window = [0; N];
    let mut n = 0;
    while n < N {
        window[n] = q15(sin(PI * (2 * n + 1) as f64 / (4 * N) as f64));
        n += 1;
    }
    window
}

/// The square root of the running sum of a Kaiser window.
const fn kaiser_bessel<const N: usize>(alpha: f64) -> [i16; N] {
    let mut sums = [0.0; N];
    let mut total = 0.0;
    let mut n = 0;
    while n <= N {
        let place = 2.0 * n as f64 / N as f64 - 1.0;
        let quarter = PI * PI * alpha * alpha * (1.0 - place * place) / 4.0;
        // The Bessel function of order 0, by its series.
        let (mut bessel, mut term, mut k) = (1.0, 1.0, 1);
        while k < 50 {
            term *= quarter / (k * k) as f64;
            bessel += term;
            k += 1;
        }
        total += bessel;
        if n < N {
            sums[n] = total;
        }
        n += 1;
    }
    let mut window = [0; N];
    n = 0;
    while n < N {
        window[n] = q15(sqrt(sums[n] / total));
        n += 1;
    }
    window
}

/// DCT-IV in place, divided by 4, of lines shifted to the right.
///
/// The angles of the two rotations are those of the sine window of the same size: `sines[2n]` is
/// the sine of the angle of point `n`, and its mirror is the cosine. Together they turn too far by
/// the angle of point 0, so small that its cosine is 1.
fn transform(lines: &mut [i32], sines: &[i16], shift: u32) {
    let points = lines.as_chunks_mut::<2>().0;
    let sines = sines.as_chunks::<2>().0;
    rotate_ends(points, sines, |front, back, front_sines, back_sines| {
        let point = [front[0] >> shift, back[1] >> shift];
        let mirror = [back[0] >> shift, front[1] >> shift];
        *front = rotate(point, [back_sines[1], front_sines[0]]);
        *back = rotate(mirror, [front_sines[1], back_sines[0]]);
    });
    fft(points);
    let excess = 2 * sines[0][0];
    let correct = |[re, im]: [i32; 2]| [re - mul16(im, excess), mul_add16(im, re, excess)];
    rotate_ends(points, sines, |front, back, front_sines, back_sines| {
        let point = correct(rotate(*front, [back_sines[1], front_sines[0]]));
        let mirror = correct(rotate(*back, [front_sines[1], back_sines[0]]));
        *front = [point[0], -mirror[1]];
        *back = [mirror[0], -point[1]];
    });
}

/// Calls `f` on each pair of points at the same distance from the ends, with their sines.
#[inline(always)]
fn rotate_ends(
    points: &mut [[i32; 2]],
    sines: &[[i16; 2]],
    f: impl Fn(&mut [i32; 2], &mut [i32; 2], &[i16; 2], &[i16; 2]),
) {
    let (front, back) = points.split_at_mut(points.len() / 2);
    let points = front.iter_mut().zip(back.iter_mut().rev());
    let sines = sines.iter().zip(sines.iter().rev());
    points.zip(sines).for_each(|((front, back), (front_sines, back_sines))| f(front, back, front_sines, back_sines));
}

/// Half of a complex number turned back by the angle of this cosine and sine.
#[inline(always)]
fn rotate([re, im]: [i32; 2], [cos, sin]: [i16; 2]) -> [i32; 2] {
    [mul_add16(mul16(re, cos), im, sin), mul16(im, cos) - mul16(re, sin)]
}

const LARGEST_FFT: usize = FRAME / 2;

/// The cosines and sines of the first three quarters of a turn.
static TURN: [[i16; 2]; LARGEST_FFT * 3 / 4] = {
    let mut turn = [[0; 2]; LARGEST_FFT * 3 / 4];
    let mut n = 0;
    while n < turn.len() {
        let angle = 2.0 * PI * n as f64 / LARGEST_FFT as f64;
        turn[n] = [q15(cos(angle)), q15(sin(angle))];
        n += 1;
    }
    turn
};

/// In place, for 64 or 512 points.
fn fft(points: &mut [[i32; 2]]) {
    let size = points.len();
    let mut reversed = 0;
    for i in 0..size {
        if i < reversed && reversed < size {
            points.swap(i, reversed);
        }
        // Counts with the bits in reverse: the carry goes down from the top.
        reversed ^= size - (size >> 1 >> (i + 1).trailing_zeros());
    }

    let mut span = 1;
    if size.trailing_zeros() % 2 == 1 {
        for [a, b] in points.as_chunks_mut::<2>().0 {
            (*a, *b) = ([a[0] + b[0], a[1] + b[1]], [a[0] - b[0], a[1] - b[1]]);
        }
        span = 2;
    }
    while span < size {
        for block in points.chunks_exact_mut(4 * span) {
            butterflies(block, span);
        }
        span *= 4;
    }
}

/// Makes one transform of `4 * span` points out of four of `span` points: those of the points 0, 2,
/// 1 and 3 modulo 4, as the reversed bits leave them.
fn butterflies(block: &mut [[i32; 2]], span: usize) {
    let (even, odd) = block.split_at_mut(2 * span);
    let ((first, third), (second, fourth)) = (even.split_at_mut(span), odd.split_at_mut(span));
    let step = LARGEST_FFT / (4 * span);
    for (n, (((a, c), b), d)) in first.iter_mut().zip(third).zip(second).zip(fourth).enumerate() {
        let turned = |point: [i32; 2], angle: usize| match TURN.get(angle) {
            Some(turn) if angle > 0 => rotate(point, *turn).map(|x| x << 1),
            _ => point,
        };
        let (tb, tc, td) = (turned(*b, n * step), turned(*c, 2 * n * step), turned(*d, 3 * n * step));
        let even_sum = [a[0] + tc[0], a[1] + tc[1]];
        let even_difference = [a[0] - tc[0], a[1] - tc[1]];
        let odd_sum = [tb[0] + td[0], tb[1] + td[1]];
        let odd_difference = [tb[0] - td[0], tb[1] - td[1]];
        *a = [even_sum[0] + odd_sum[0], even_sum[1] + odd_sum[1]];
        *b = [even_sum[0] - odd_sum[0], even_sum[1] - odd_sum[1]];
        *c = [even_difference[0] + odd_difference[1], even_difference[1] - odd_difference[0]];
        *d = [even_difference[0] - odd_difference[1], even_difference[1] + odd_difference[0]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_match_their_definition() {
        for (size, sines) in [(FRAME, Shape::Sine.long().as_slice()), (SHORT, Shape::Sine.short())] {
            let lines: Vec<i32> = (0..size as i32).map(|n| (n * 7_919 % 4_001 - 2_000) * 500).collect();
            let mut transformed = lines.clone();
            transform(&mut transformed, sines, 0);
            let mut noise = 0.0;
            for (n, out) in transformed.iter().enumerate() {
                let angle = |k: usize| PI / size as f64 * (n as f64 + 0.5) * (k as f64 + 0.5);
                let exact: f64 = lines.iter().enumerate().map(|(k, line)| *line as f64 * angle(k).cos()).sum();
                noise += (exact / 4.0 - *out as f64).powi(2);
            }
            // The energy of the output is that of the lines, times half the size.
            let signal: f64 = lines.iter().map(|line| (*line as f64 / 4.0).powi(2)).sum::<f64>() * size as f64 / 2.0;
            let quality = 10.0 * (signal / noise).log10();
            assert!(quality > 85.0, "{size}: {quality}");
        }
    }

    #[test]
    fn windows_overlap_to_one() {
        for shape in [Shape::Sine, Shape::KaiserBessel] {
            for window in [shape.long().as_slice(), shape.short()] {
                for (rise, fall) in window.iter().zip(window.iter().rev()) {
                    let power = [rise, fall].map(|x| (*x as f64 / 32_768.0).powi(2)).iter().sum::<f64>();
                    assert!((power - 1.0).abs() < 1e-4, "{shape:?}: {power}");
                }
            }
        }
    }

    #[test]
    fn the_loudest_spectrum_does_not_overflow() {
        let mut filterbank = Filterbank::new();
        for sequence in [Sequence::Long, Sequence::Start, Sequence::Short, Sequence::Stop] {
            for signs in [0u32, 0x5555_5555, 0x9999_9999, 0xF0F0_0F0F] {
                let mut spectrum = [super::super::spectrum::LIMIT * 2; FRAME];
                for (n, line) in spectrum.iter_mut().enumerate() {
                    if signs >> (n % 32) & 1 == 1 {
                        *line = -*line;
                    }
                }
                filterbank.add(&mut spectrum, sequence, Shape::Sine, Shape::KaiserBessel);
                filterbank.finish(&[spectrum], &mut [0; FRAME]);
            }
        }
    }
}
