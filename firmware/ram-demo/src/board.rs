//! Registers of the Anyka AK1052C, read from the boot ROM and the original stage 1.
use core::ptr::{read_volatile, write_volatile};

use display::{CHIPS, Lines};

const TIMER: usize = 0x40_0018;
const TIMER_MHZ: u32 = 26;
const TIMER_LONGEST_US: u32 = 1_000_000;

const PINMUX_A: usize = 0x40_0074;
const PINMUX_B: usize = 0x40_0108;

struct Bank {
    /// A cleared bit makes the pin an output.
    input: usize,
    output: usize,
}

const BANKS: [Bank; 2] = [Bank { input: 0x40_007C, output: 0x40_0080 }, Bank { input: 0x40_0084, output: 0x40_0088 }];

const CLOCK_PINS: [u8; CHIPS] = [6, 49, 38];
const DATA_PINS: [u8; CHIPS] = [50, 48, 1];

fn modify(address: usize, clear: u32, set: u32) {
    // SAFETY: only called with the register addresses above, by the single thread that runs here.
    unsafe { write_volatile(address as *mut u32, read_volatile(address as *const u32) & !clear | set) }
}

/// The boot ROM's own delay (0x03BC), which waits on a 26 MHz countdown.
pub fn delay_us(mut us: u32) {
    while us > 0 {
        let part = us.min(TIMER_LONGEST_US);
        // SAFETY: the timer register, which nothing else uses once the ROM has called us.
        unsafe {
            write_volatile(TIMER as *mut u32, 1 << 28);
            write_volatile(TIMER as *mut u32, part * TIMER_MHZ);
            modify(TIMER, 0, 0b11 << 26);
            while read_volatile(TIMER as *const u32) & 1 << 29 == 0 {}
            write_volatile(TIMER as *mut u32, 1 << 28);
        }
        us -= part;
    }
}

/// The bits of `pins` in each GPIO bank.
const fn masks(pins: [u8; CHIPS]) -> [u32; 2] {
    let mut masks = [0; 2];
    let mut i = 0;
    while i < CHIPS {
        masks[pins[i] as usize / 32] |= 1 << (pins[i] % 32);
        i += 1;
    }
    masks
}

/// The lines of the LED drivers.
pub struct Leds(());

impl Leds {
    const CLOCK: [u32; 2] = masks(CLOCK_PINS);
    const DATA: [u32; 2] = masks(DATA_PINS);

    pub fn claim() -> Self {
        // Pins 48-50, 1 and 6, then 38, as plain GPIO.
        modify(PINMUX_A, 0b111 << 5 | 0b11 << 17 | 0b11 << 19, 0);
        modify(PINMUX_B, 0b111 << 19, 0);
        for (bank, (clock, data)) in BANKS.iter().zip(Self::CLOCK.into_iter().zip(Self::DATA)) {
            modify(bank.output, 0, clock | data);
            modify(bank.input, clock | data, 0);
        }
        Self(())
    }
}

impl Lines for Leds {
    fn clock(&mut self, high: bool) {
        for (bank, mask) in BANKS.iter().zip(Self::CLOCK) {
            if high { modify(bank.output, 0, mask) } else { modify(bank.output, mask, 0) }
        }
    }

    fn data(&mut self, high: [bool; CHIPS]) {
        let mut set = [0; 2];
        for (pin, high) in DATA_PINS.into_iter().zip(high) {
            set[usize::from(pin / 32)] |= u32::from(high) << (pin % 32);
        }
        for ((bank, mask), set) in BANKS.iter().zip(Self::DATA).zip(set) {
            modify(bank.output, mask, set);
        }
    }

    fn settle(&mut self) {
        delay_us(1);
    }
}
