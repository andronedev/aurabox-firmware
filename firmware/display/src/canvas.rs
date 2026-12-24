use crate::sm1640::{CHIPS, Frame, GRIDS};

pub const SIZE: usize = 10;

/// A channel goes from 0 (off) to `SHADES` (always on).
///
/// The chips light each LED for one 500 us slot every 8 ms. A shade only stays
/// steady if its whole cycle fits in that slot: this is how many frames do.
pub const SHADES: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);
    pub const RED: Self = Self::new(SHADES, 0, 0);
    pub const GREEN: Self = Self::new(0, SHADES, 0);
    pub const BLUE: Self = Self::new(0, 0, SHADES);
    pub const WHITE: Self = Self::new(SHADES, SHADES, SHADES);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas([[Rgb; SIZE]; SIZE]);

impl Canvas {
    pub fn from_fn(mut color: impl FnMut(usize, usize) -> Rgb) -> Self {
        let mut canvas = Self([[Rgb::BLACK; SIZE]; SIZE]);
        for (y, row) in canvas.0.iter_mut().enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = color(x, y);
            }
        }
        canvas
    }

    /// One text line per row; every `#` takes `color`.
    pub fn from_drawing(drawing: [&[u8; SIZE]; SIZE], color: Rgb) -> Self {
        Self::from_fn(|x, y| if drawing[y][x] == b'#' { color } else { Rgb::BLACK })
    }

    /// The frames to send in a loop. They are all equal, so one is enough, when
    /// every channel is either off or full.
    pub fn frames(&self) -> [Frame; SHADES as usize] {
        let mut frames = [[[0; GRIDS]; CHIPS]; SHADES as usize];
        for (y, row) in self.0.iter().enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                let led = y * SIZE + (SIZE - 1 - x);
                let (chip, group, bit) = (led / 40, led % 40 / 8, led % 8);
                for (threshold, frame) in frames.iter_mut().enumerate() {
                    for (channel, level) in [pixel.r, pixel.g, pixel.b].into_iter().enumerate() {
                        if usize::from(level) > threshold {
                            frame[chip][group * 3 + channel] |= 1 << bit;
                        }
                    }
                }
            }
        }
        frames
    }
}
