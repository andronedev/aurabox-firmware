//! Temporal noise shaping: a filter that runs along the spectrum, and gives the noise of the
//! quantization the envelope of the sound.

use super::spectrum::LIMIT;
use crate::fixed::table::{round, sin};

pub const MAX_ORDER: usize = 12;

#[derive(Clone, Copy)]
pub struct Filter {
    /// In spectral lines.
    pub start: u16,
    pub end: u16,
    pub order: usize,
    /// From the highest line to the lowest one.
    pub downwards: bool,
    /// Whether the coefficients are on 4 bits, or on 3.
    pub fine: bool,
    pub reflections: [i8; MAX_ORDER],
}

impl Filter {
    pub const EMPTY: Self =
        Self { start: 0, end: 0, order: 0, downwards: false, fine: false, reflections: [0; MAX_ORDER] };

    pub fn apply(&self, spectrum: &mut [i32]) {
        let lines = &mut spectrum[self.start as usize..self.end as usize];
        if self.downwards {
            lines.reverse();
        }
        let (coefficients, fraction) = self.coefficients();
        let coefficients = &coefficients[..self.order];
        for n in 0..lines.len() {
            let (past, rest) = lines.split_at_mut(n);
            let predicted =
                past.iter().rev().zip(coefficients).fold(0, |sum, (line, c)| sum + *line as i64 * *c as i64);
            let line = rest[0] as i64 - (predicted >> fraction);
            rest[0] = line.clamp(-LIMIT as i64, LIMIT as i64) as i32;
        }
        if self.downwards {
            lines.reverse();
        }
    }

    /// From reflection coefficients to those of a direct filter, and their fractional bits: as many
    /// as the largest one leaves, for the errors come back at each line.
    fn coefficients(&self) -> ([i32; MAX_ORDER], u32) {
        let (mut coefficients, mut fraction) = ([0; MAX_ORDER], 30);
        for (m, index) in self.reflections[..self.order].iter().enumerate() {
            let reflection = REFLECTIONS[self.fine as usize][(index + 8) as usize & 15];
            let previous = coefficients;
            for i in 0..m {
                coefficients[i] += ((previous[m - 1 - i] as i64 * reflection as i64) >> 31) as i32;
            }
            coefficients[m] = reflection >> (31 - fraction);
            if coefficients.iter().any(|c| c.unsigned_abs() > 1 << 30) {
                coefficients.iter_mut().for_each(|c| *c >>= 1);
                fraction -= 1;
            }
        }
        (coefficients, fraction)
    }
}

/// With 31 fractional bits, from -8 to 7: for coefficients of 3 bits, then of 4.
static REFLECTIONS: [[i32; 16]; 2] = {
    let mut reflections = [[0; 16]; 2];
    let mut i = 0;
    while i < 32 {
        let (bits, index) = (3 + i / 16, (i % 16) as i32 - 8);
        let half = (1 << (bits - 1)) as f64;
        if index as f64 >= -half && (index as f64) < half {
            let steps = if index < 0 { half + 0.5 } else { half - 0.5 };
            let angle = index as f64 / steps * core::f64::consts::FRAC_PI_2;
            reflections[i / 16][i % 16] = round(sin(angle) * 2_147_483_648.0) as i32;
        }
        i += 1;
    }
    reflections
};
