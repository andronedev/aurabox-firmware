//! The lines of the three LED drivers.

use core::arch::asm;
use core::ptr::write_volatile;

use display::{CHIPS, Lines};

use crate::pins::{BANKS, PINMUX_A, PINMUX_B};
use crate::registers::{modify, read};
use crate::time::Countdown;

/// Clock pins of chips 0, 1 and 2, then their data pins: 6, 49, 38 and 50, 48, 1.
const CLOCK_A: u32 = 1 << 6;
const CLOCK_B: u32 = 1 << (49 - 32) | 1 << (38 - 32);
const DATA_0_B: u32 = 50 - 32;
const DATA_1_B: u32 = 48 - 32;
const DATA_2_A: u32 = 1;
const DATA_A: u32 = 1 << DATA_2_A;
const DATA_B: u32 = 1 << DATA_0_B | 1 << DATA_1_B;

/// How many times a pin register can be written in a millisecond.
fn pin_writes_per_ms() -> u32 {
    let pins = read(BANKS[0].output);
    let millisecond = Countdown::start(1_000);
    let mut writes = 0;
    while millisecond.running() {
        for _ in 0..16 {
            write_a(pins);
            write_a(pins);
            write_a(pins);
            write_a(pins);
        }
        writes += 64;
    }
    writes
}

#[inline(always)]
fn spin(turns: u32) {
    for _ in 0..turns {
        // SAFETY: does nothing; it only keeps the loop.
        unsafe { asm!("nop", options(nomem, nostack, preserves_flags)) }
    }
}

/// Turns of `spin` in a millisecond.
fn spins_per_ms() -> u32 {
    const BATCH: u32 = 50;
    let millisecond = Countdown::start(1_000);
    let mut turns = 0;
    while millisecond.running() {
        spin(BATCH);
        turns += BATCH;
    }
    turns
}

pub struct Leds {
    /// Turns of `spin` that complete two pin writes to the 400 ns the chips ask for.
    hold: u32,
    /// The other pins of each bank, kept as they were when the message started.
    others_a: u32,
    others_b: u32,
}

#[inline(always)]
fn write_a(pins: u32) {
    // SAFETY: a GPIO output register, which no interrupt touches.
    unsafe { write_volatile(BANKS[0].output as *mut u32, pins) }
}

#[inline(always)]
fn write_b(pins: u32) {
    // SAFETY: as in `write_a`.
    unsafe { write_volatile(BANKS[1].output as *mut u32, pins) }
}

impl Leds {
    /// Before the tick starts: it measures the speed of the pins with the same timer.
    pub fn claim() -> Self {
        // Pins 48-50, 1 and 6, then 38, as plain GPIO.
        modify(PINMUX_A, 0b111 << 5 | 0b11 << 17 | 0b11 << 19, 0);
        modify(PINMUX_B, 0b111 << 19, 0);
        for (bank, pins) in BANKS.iter().zip([CLOCK_A | DATA_A, CLOCK_B | DATA_B]) {
            modify(bank.output, 0, pins);
            modify(bank.input, pins, 0);
        }
        let missing_ns = 400_u32.saturating_sub(2_000_000 / pin_writes_per_ms());
        Self { hold: (spins_per_ms() * missing_ns).div_ceil(1_000_000), others_a: 0, others_b: 0 }
    }
}

impl Lines for Leds {
    fn start(&mut self) {
        let (a, b) = (read(BANKS[0].output), read(BANKS[1].output));
        self.others_a = a & !(CLOCK_A | DATA_A);
        self.others_b = b & !(CLOCK_B | DATA_B);
        write_a(self.others_a | CLOCK_A);
        write_b(self.others_b | CLOCK_B);
        spin(self.hold);
        write_a(self.others_a);
        write_b(self.others_b);
    }

    /// Starts and ends with the clocks low. Chips 0 and 2 have their clock and their
    /// data in different banks: data only changes once every clock has fallen.
    #[inline(always)]
    fn send(&mut self, bytes: [u8; CHIPS]) {
        let (others_a, others_b, hold) = (self.others_a, self.others_b, self.hold);
        let mut bits = u32::from(bytes[0]) | u32::from(bytes[1]) << 8 | u32::from(bytes[2]) << 16;
        let mut a = others_a | (bits >> 16 & 1) << DATA_2_A;
        write_a(a);
        for _ in 0..8 {
            let b = others_b | (bits & 1) << DATA_0_B | (bits >> 8 & 1) << DATA_1_B;
            write_b(b);
            spin(hold);
            write_b(b | CLOCK_B);
            write_a(a | CLOCK_A);
            spin(hold);
            write_b(b);
            bits >>= 1;
            a = others_a | (bits >> 16 & 1) << DATA_2_A;
            write_a(a);
        }
    }

    fn stop(&mut self) {
        write_a(self.others_a);
        write_b(self.others_b);
        spin(self.hold);
        write_a(self.others_a | CLOCK_A);
        write_b(self.others_b | CLOCK_B);
        spin(self.hold);
        write_a(self.others_a | CLOCK_A | DATA_A);
        write_b(self.others_b | CLOCK_B | DATA_B);
        spin(self.hold);
    }
}
