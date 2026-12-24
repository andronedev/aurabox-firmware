use crate::sm1640::{CHIPS, ChipData, GRIDS};

pub const SIZE: usize = 10;

/// A channel goes from 0 (off) to `LEVELS` (always on).
pub const LEVELS: u8 = 15;

/// Spreads the lit steps of a channel over the cycle: at any level they stay as far apart as possible.
const THRESHOLD: [u8; LEVELS as usize] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Full-saturation hue; `position` wraps every `3 * LEVELS` steps.
    pub fn hue(position: u32) -> Self {
        let level = (position % u32::from(LEVELS)) as u8;
        let rest = LEVELS - level;
        match position / u32::from(LEVELS) % 3 {
            0 => Self::new(rest, level, 0),
            1 => Self::new(0, rest, level),
            _ => Self::new(level, 0, rest),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas([[Rgb; SIZE]; SIZE]);

impl Default for Canvas {
    fn default() -> Self {
        Self::filled(Rgb::BLACK)
    }
}

impl Canvas {
    pub const fn filled(color: Rgb) -> Self {
        Self([[color; SIZE]; SIZE])
    }

    pub fn from_fn(mut color: impl FnMut(usize, usize) -> Rgb) -> Self {
        let mut canvas = Self::default();
        for (y, row) in canvas.0.iter_mut().enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = color(x, y);
            }
        }
        canvas
    }

    /// The LEDs to light at one step of the dithering cycle. The LEDs are only on
    /// or off, so shades come from repeating this with `step` growing by one.
    pub fn render(&self, step: u32) -> [ChipData; CHIPS] {
        let mut chips = [[0; GRIDS]; CHIPS];
        for (y, row) in self.0.iter().enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                let led = y * SIZE + (SIZE - 1 - x);
                let phase = (step as usize + 7 * x + 4 * y) % THRESHOLD.len();
                let (chip, group, bit) = (led / 40, led % 40 / 8, led % 8);
                for (channel, level) in [pixel.r, pixel.g, pixel.b].into_iter().enumerate() {
                    if level > THRESHOLD[phase] {
                        chips[chip][group * 3 + channel] |= 1 << bit;
                    }
                }
            }
        }
        chips
    }
}
