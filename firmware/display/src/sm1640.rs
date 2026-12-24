pub const CHIPS: usize = 3;
/// The chips have 16; the board uses 15.
pub const GRIDS: usize = 15;

/// For each chip, one byte per grid and one bit per LED.
pub type Frame = [[u8; GRIDS]; CHIPS];

const WRITE_AUTO_INCREMENT: u8 = 0x40;
const ADDRESS_0: u8 = 0xC0;
const DISPLAY_OFF: u8 = 0x80;
const DISPLAY_ON: u8 = 0x88;

/// The two-wire bus of the three chips, which are driven together.
pub trait Lines {
    fn start(&mut self);
    /// One byte per chip, lowest bit first.
    fn send(&mut self, bytes: [u8; CHIPS]);
    fn stop(&mut self);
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
    pub fn new(lines: L) -> Self {
        let mut chips = Self(lines);
        chips.command(WRITE_AUTO_INCREMENT);
        chips
    }

    /// The chips keep the frame and refresh the LEDs by themselves.
    pub fn show(&mut self, chips: &Frame) {
        self.0.start();
        self.0.send([ADDRESS_0; CHIPS]);
        for grid in 0..GRIDS {
            self.0.send([chips[0][grid], chips[1][grid], chips[2][grid]]);
        }
        self.0.stop();
    }

    /// Rewrites a single grid, about eight times faster than a frame.
    pub fn show_grid(&mut self, grid: u8, bytes: [u8; CHIPS]) {
        self.0.start();
        self.0.send([ADDRESS_0 | grid; CHIPS]);
        self.0.send(bytes);
        self.0.stop();
    }

    pub fn on(&mut self, brightness: Brightness) {
        self.command(DISPLAY_ON | brightness.0);
    }

    pub fn off(&mut self) {
        self.command(DISPLAY_OFF);
    }

    fn command(&mut self, command: u8) {
        self.0.start();
        self.0.send([command; CHIPS]);
        self.0.stop();
    }
}
