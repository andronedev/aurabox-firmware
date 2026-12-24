pub const CHIPS: usize = 3;
/// The chips have 16; the board uses 15.
pub const GRIDS: usize = 15;

/// For each chip, one byte per grid and one bit per LED.
pub type Frame = [[u8; GRIDS]; CHIPS];

const WRITE_AUTO_INCREMENT: u8 = 0x40;
const ADDRESS_0: u8 = 0xC0;
const DISPLAY_OFF: u8 = 0x80;
const DISPLAY_ON: u8 = 0x88;

/// The clock and data lines of the three chips, driven together.
pub trait Lines {
    fn clock(&mut self, high: bool);
    fn data(&mut self, high: [bool; CHIPS]);
    /// Waits until the chips have seen the last change (half a clock period).
    fn settle(&mut self);
}

/// Shared by every LED of a chip, from 0 to 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brightness(u8);

impl Brightness {
    pub const fn new(level: u8) -> Self {
        assert!(level < 8);
        Self(level)
    }
}

pub struct Sm1640<L>(L);

impl<L: Lines> Sm1640<L> {
    pub fn new(mut lines: L) -> Self {
        lines.data([true; CHIPS]);
        lines.clock(true);
        lines.settle();
        let mut chips = Self(lines);
        chips.command(WRITE_AUTO_INCREMENT);
        chips
    }

    /// The chips keep the frame and refresh the LEDs by themselves.
    pub fn show(&mut self, chips: &Frame) {
        self.start();
        self.byte([ADDRESS_0; CHIPS]);
        for grid in 0..GRIDS {
            self.byte([chips[0][grid], chips[1][grid], chips[2][grid]]);
        }
        self.stop();
    }

    pub fn on(&mut self, brightness: Brightness) {
        self.command(DISPLAY_ON | brightness.0);
    }

    pub fn off(&mut self) {
        self.command(DISPLAY_OFF);
    }

    fn command(&mut self, command: u8) {
        self.start();
        self.byte([command; CHIPS]);
        self.stop();
    }

    fn start(&mut self) {
        self.0.data([false; CHIPS]);
        self.0.settle();
        self.0.clock(false);
        self.0.settle();
    }

    fn stop(&mut self) {
        self.0.data([false; CHIPS]);
        self.0.settle();
        self.0.clock(true);
        self.0.settle();
        self.0.data([true; CHIPS]);
        self.0.settle();
    }

    fn byte(&mut self, bytes: [u8; CHIPS]) {
        for bit in 0..8 {
            self.0.data(bytes.map(|byte| byte >> bit & 1 == 1));
            self.0.settle();
            self.0.clock(true);
            self.0.settle();
            self.0.clock(false);
        }
    }
}
