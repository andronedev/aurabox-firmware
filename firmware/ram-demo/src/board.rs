//! Registers of the Anyka AK1052C, read from the boot ROM and the original stage 1.
use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};

use display::{CHIPS, Lines};

const TIMER: usize = 0x40_0018;
const TIMER_MHZ: u32 = 26;

const PINMUX_A: usize = 0x40_0074;
const PINMUX_B: usize = 0x40_0108;

struct Bank {
    /// A cleared bit makes the pin an output.
    input: usize,
    output: usize,
}

const BANKS: [Bank; 2] = [Bank { input: 0x40_007C, output: 0x40_0080 }, Bank { input: 0x40_0084, output: 0x40_0088 }];

/// Bits 5:0 = N, for a PLL at 4N + 180 MHz; bits 20:17 and 30:27 = dividers less
/// one; bit 12 starts a change and reads 0 once it is done.
const CLOCK: usize = 0x40_0004;
const CLOCK_CHANGE: u32 = 1 << 12;

/// Clock pins of chips 0, 1 and 2, then their data pins: 6, 49, 38 and 50, 48, 1.
const CLOCK_A: u32 = 1 << 6;
const CLOCK_B: u32 = 1 << (49 - 32) | 1 << (38 - 32);
const DATA_0_B: u32 = 50 - 32;
const DATA_1_B: u32 = 48 - 32;
const DATA_2_A: u32 = 1;
const DATA_A: u32 = 1 << DATA_2_A;
const DATA_B: u32 = 1 << DATA_0_B | 1 << DATA_1_B;

fn modify(address: usize, clear: u32, set: u32) {
    // SAFETY: only called with the register addresses above, by the single thread that runs here.
    unsafe { write_volatile(address as *mut u32, read_volatile(address as *const u32) & !clear | set) }
}

/// The 26 MHz countdown used by the boot ROM's own delay (0x03BC).
pub struct Countdown(());

impl Countdown {
    /// At most 2.5 s.
    pub fn start(us: u32) -> Self {
        // SAFETY: the timer register, which nothing else uses once the ROM has called us.
        unsafe {
            write_volatile(TIMER as *mut u32, 1 << 28);
            write_volatile(TIMER as *mut u32, us * TIMER_MHZ);
        }
        modify(TIMER, 0, 0b11 << 26);
        Self(())
    }

    pub fn running(&self) -> bool {
        // SAFETY: as above.
        unsafe { read_volatile(TIMER as *const u32) & 1 << 29 == 0 }
    }
}

pub fn delay_ms(ms: u32) {
    for _ in 0..ms {
        let millisecond = Countdown::start(1_000);
        while millisecond.running() {}
    }
}

/// GPIO 41. The original firmware raises it at switch-on and lowers it at
/// switch-off, but USB boot starts before that. Without it the screen is dim and
/// flickers, even on a still picture (seen on the box).
pub fn set_main_power(on: bool) {
    const PIN: u32 = 1 << (41 - 32);
    modify(PINMUX_B, 0b11 << 27, 0);
    if on { modify(BANKS[1].output, 0, PIN) } else { modify(BANKS[1].output, PIN, 0) }
    modify(BANKS[1].input, PIN, 0);
}

pub fn clock_register() -> u32 {
    // SAFETY: reading the clock register has no effect.
    unsafe { read_volatile(CLOCK as *const u32) }
}

/// The setting the original application starts with (`0x8B6980`): PLL at 228 MHz,
/// processor and pins at 114 MHz. USB boot leaves them at 60 MHz.
pub fn application_clock(usb_boot: u32) -> u32 {
    usb_boot & !(0x3F | 0xF << 17 | 0xF << 27) | 12 | 1 << 27
}

pub fn set_clock(clock: u32) {
    // SAFETY: the clock register, given its own value at start or the original application's.
    unsafe { write_volatile(CLOCK as *mut u32, clock | CLOCK_CHANGE) }
    while clock_register() & CLOCK_CHANGE != 0 {}
}

/// How many times a pin register can be written in a millisecond.
pub fn pin_writes_per_ms() -> u32 {
    // SAFETY: reads a GPIO output register, then writes the same value back.
    let pins = unsafe { read_volatile(BANKS[0].output as *const u32) };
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
pub fn spins_per_ms() -> u32 {
    const BATCH: u32 = 50;
    let millisecond = Countdown::start(1_000);
    let mut turns = 0;
    while millisecond.running() {
        spin(BATCH);
        turns += BATCH;
    }
    turns
}

/// The original firmware leaves the caches off before USB boot, which makes code
/// in RAM several times slower. The data cache would need the MMU.
pub fn set_instruction_cache(on: bool) {
    // SAFETY: empties the cache before changing its enable bit; memory stays coherent.
    unsafe {
        asm!(
            "mcr p15, 0, {zero}, c7, c5, 0",
            "mrc p15, 0, {control}, c1, c0, 0",
            "bic {control}, {control}, #0x1000",
            "orr {control}, {control}, {bit}",
            "mcr p15, 0, {control}, c1, c0, 0",
            zero = in(reg) 0,
            bit = in(reg) u32::from(on) << 12,
            control = out(reg) _,
            options(nostack),
        );
    }
}

/// The lines of the LED drivers.
///
/// A pin write takes 430 ns at the USB boot clock whatever the processor does, so
/// the number of writes per bit decides how many frames are sent in a second.
pub struct Leds {
    /// Turns of `spin` that complete two pin writes to the 400 ns the chips ask for.
    hold: u32,
    /// The other pins of each bank, kept as they were when the message started.
    others_a: u32,
    others_b: u32,
}

#[inline(always)]
fn write_a(pins: u32) {
    // SAFETY: a GPIO output register, driven by the single thread that runs here.
    unsafe { write_volatile(BANKS[0].output as *mut u32, pins) }
}

#[inline(always)]
fn write_b(pins: u32) {
    // SAFETY: as in `write_a`.
    unsafe { write_volatile(BANKS[1].output as *mut u32, pins) }
}

impl Leds {
    pub fn claim(spins_per_ms: u32, pin_writes_per_ms: u32) -> Self {
        // Pins 48-50, 1 and 6, then 38, as plain GPIO.
        modify(PINMUX_A, 0b111 << 5 | 0b11 << 17 | 0b11 << 19, 0);
        modify(PINMUX_B, 0b111 << 19, 0);
        for (bank, pins) in BANKS.iter().zip([CLOCK_A | DATA_A, CLOCK_B | DATA_B]) {
            modify(bank.output, 0, pins);
            modify(bank.input, pins, 0);
        }
        let missing_ns = 400_u32.saturating_sub(2_000_000 / pin_writes_per_ms);
        Self { hold: (spins_per_ms * missing_ns).div_ceil(1_000_000), others_a: 0, others_b: 0 }
    }
}

impl Lines for Leds {
    fn start(&mut self) {
        // SAFETY: as in `write_a`.
        let (a, b) = unsafe { (read_volatile(BANKS[0].output as *const u32), read_volatile(BANKS[1].output as *const u32)) };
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
