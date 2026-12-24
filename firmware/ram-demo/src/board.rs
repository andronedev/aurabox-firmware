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

const CLOCK_PINS: [u8; CHIPS] = [6, 49, 38];
const DATA_PINS: [u8; CHIPS] = [50, 48, 1];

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

const CLOCK: [u32; 2] = masks(CLOCK_PINS);
const DATA: [u32; 2] = masks(DATA_PINS);

/// The lines of the LED drivers.
pub struct Leds {
    /// Turns of `spin` that hold a level for the 400 ns the chips ask for.
    hold: u32,
    /// The other pins of each bank, kept as they were when the message started.
    others: [u32; 2],
}

impl Leds {
    pub fn claim(spins_per_ms: u32) -> Self {
        // Pins 48-50, 1 and 6, then 38, as plain GPIO.
        modify(PINMUX_A, 0b111 << 5 | 0b11 << 17 | 0b11 << 19, 0);
        modify(PINMUX_B, 0b111 << 19, 0);
        for (bank, pins) in BANKS.iter().zip([CLOCK[0] | DATA[0], CLOCK[1] | DATA[1]]) {
            modify(bank.output, 0, pins);
            modify(bank.input, pins, 0);
        }
        Self { hold: spins_per_ms / 2_500 + 1, others: [0; 2] }
    }

    #[inline(always)]
    fn set(&self, pins: [u32; 2]) {
        for ((bank, pins), others) in BANKS.iter().zip(pins).zip(self.others) {
            // SAFETY: a GPIO output register, driven by the single thread that runs here.
            unsafe { write_volatile(bank.output as *mut u32, others | pins) }
        }
    }

    #[inline(always)]
    fn hold(&self, pins: [u32; 2]) {
        self.set(pins);
        spin(self.hold);
    }
}

/// `bits` holds the next bit of each chip in its lowest position.
#[inline(always)]
fn data_pins(bits: [u32; CHIPS]) -> [u32; 2] {
    let mut pins = [0; 2];
    for (bit, pin) in bits.into_iter().zip(DATA_PINS) {
        pins[usize::from(pin / 32)] |= (bit & 1) << (pin % 32);
    }
    pins
}

#[inline(always)]
fn with_clock(pins: [u32; 2]) -> [u32; 2] {
    [pins[0] | CLOCK[0], pins[1] | CLOCK[1]]
}

impl Lines for Leds {
    fn start(&mut self) {
        for (others, (bank, pins)) in self.others.iter_mut().zip(BANKS.iter().zip(with_clock(DATA))) {
            // SAFETY: as in `set`.
            *others = unsafe { read_volatile(bank.output as *const u32) } & !pins;
        }
        self.hold(with_clock([0; 2]));
        self.set([0; 2]);
    }

    fn send(&mut self, bytes: [u8; CHIPS]) {
        let mut bits = bytes.map(u32::from);
        for _ in 0..8 {
            let pins = data_pins(bits);
            self.hold(pins);
            self.hold(with_clock(pins));
            // The clock falls on its own: a chip with its data in the other bank
            // would see a start or a stop if both changed in the same step.
            self.set(pins);
            bits = bits.map(|bits| bits >> 1);
        }
    }

    fn stop(&mut self) {
        self.hold([0; 2]);
        self.hold(with_clock([0; 2]));
        self.hold(with_clock(DATA));
    }
}
