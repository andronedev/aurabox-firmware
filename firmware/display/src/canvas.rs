use crate::sm1640::{CHIPS, Frame, GRIDS};

pub const SIZE: usize = 10;

/// Everything a pixel can show: each of its three LEDs is on or off.
///
/// Shades do not work here. The chips light an LED for one slot every 8 ms with the
/// data they hold at that moment, so blinking it faster still flickers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Color {
    #[default]
    Black = 0b000,
    Red = 0b001,
    Green = 0b010,
    Yellow = 0b011,
    Blue = 0b100,
    Magenta = 0b101,
    Cyan = 0b110,
    White = 0b111,
}

impl Color {
    pub const ALL: [Self; 8] = [
        Self::Black,
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Blue,
        Self::Magenta,
        Self::Cyan,
        Self::White,
    ];

    /// From its red, green and blue bits, which the original application uses too.
    pub fn from_bits(bits: u8) -> Option<Self> {
        Self::ALL.get(usize::from(bits)).copied()
    }
}

const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// A canvas in half its size, for those that are kept: two pixels in a byte, the first in the
/// low half, row by row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packed(pub [u8; SIZE * SIZE / 2]);

impl Packed {
    pub fn unpacked(&self) -> Canvas {
        Canvas::from_fn(|x, y| {
            let i = y * SIZE + x;
            Color::from_bits(self.0[i / 2] >> (4 * (i % 2)) & 7).unwrap_or(Color::Black)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas([[Color; SIZE]; SIZE]);

impl Canvas {
    pub fn from_fn(mut color: impl FnMut(usize, usize) -> Color) -> Self {
        let mut canvas = Self([[Color::Black; SIZE]; SIZE]);
        for (y, row) in canvas.0.iter_mut().enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = color(x, y);
            }
        }
        canvas
    }

    pub fn get(&self, x: usize, y: usize) -> Color {
        self.0[y][x]
    }

    /// Nothing happens outside of the screen.
    pub fn set(&mut self, x: usize, y: usize, color: Color) {
        if let Some(pixel) = self.0.get_mut(y).and_then(|row| row.get_mut(x)) {
            *pixel = color;
        }
    }

    /// A digit 3 pixels wide and 5 high, from its top left corner.
    pub fn draw_digit(&mut self, x: usize, y: usize, digit: usize, color: Color) {
        for (dy, row) in DIGITS[digit].into_iter().enumerate() {
            for dx in 0..3 {
                if row >> (2 - dx) & 1 == 1 {
                    self.set(x + dx, y + dy, color);
                }
            }
        }
    }

    /// One text line per row; every `#` takes `color`.
    pub fn from_drawing(drawing: [&[u8; SIZE]; SIZE], color: Color) -> Self {
        Self::from_fn(|x, y| if drawing[y][x] == b'#' { color } else { Color::Black })
    }

    pub fn frame(&self) -> Frame {
        let mut frame = [[0; GRIDS]; CHIPS];
        for (y, row) in self.0.iter().enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                let led = y * SIZE + (SIZE - 1 - x);
                let (chip, group, bit) = (led / 40, led % 40 / 8, led % 8);
                for channel in 0..3 {
                    frame[chip][group * 3 + channel] |= (*pixel as u8 >> channel & 1) << bit;
                }
            }
        }
        frame
    }
}
