//! Single pins: power of the board, amplifier, reset of the radio.

use crate::registers::modify;

pub(crate) const PINMUX_A: usize = 0x40_0074;
pub(crate) const PINMUX_B: usize = 0x40_0108;

pub(crate) struct Bank {
    /// A cleared bit makes the pin an output.
    pub input: usize,
    pub output: usize,
}

pub(crate) const BANKS: [Bank; 2] =
    [Bank { input: 0x40_007C, output: 0x40_0080 }, Bank { input: 0x40_0084, output: 0x40_0088 }];

/// The level first, then the direction: the pin never shows a wrong one.
fn drive(bank: &Bank, pin: u32, high: bool) {
    if high { modify(bank.output, 0, pin) } else { modify(bank.output, pin, 0) }
    modify(bank.input, pin, 0);
}

/// GPIO 41. The original firmware raises it at switch-on and lowers it at
/// switch-off, but USB boot starts before that. Without it the screen is dim and
/// flickers, even on a still picture (seen on the box).
pub fn set_main_power(on: bool) {
    modify(PINMUX_B, 0b11 << 27, 0);
    drive(&BANKS[1], 1 << (41 - 32), on);
}

/// GPIO 34.
pub fn set_amplifier(on: bool) {
    modify(PINMUX_B, 0b11 << 11, 0);
    drive(&BANKS[1], 1 << (34 - 32), on);
}

/// GPIO 7, low while the radio is held in reset.
pub fn set_radio(on: bool) {
    modify(PINMUX_A, 0b11 << 17, 0);
    drive(&BANKS[0], 1 << 7, on);
}
