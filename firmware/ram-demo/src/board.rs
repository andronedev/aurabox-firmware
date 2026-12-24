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

/// GPIO 41. The original firmware raises it when the box switches on and lowers
/// it when it switches off (application `0x8888F2`, `0x88896A`), but USB boot
/// starts before that. What it feeds is a guess until seen on the box.
pub fn set_main_power(on: bool) {
    const PIN: u32 = 1 << (41 - 32);
    modify(PINMUX_B, 0b11 << 27, 0);
    if on { modify(BANKS[1].output, 0, PIN) } else { modify(BANKS[1].output, PIN, 0) }
    modify(BANKS[1].input, PIN, 0);
}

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

/// The lines of the LED drivers.
pub struct Leds {
    half_period: u32,
}

impl Leds {
    const CLOCK: [u32; 2] = masks(CLOCK_PINS);
    const DATA: [u32; 2] = masks(DATA_PINS);

    pub fn claim(spins_per_ms: u32) -> Self {
        // Pins 48-50, 1 and 6, then 38, as plain GPIO.
        modify(PINMUX_A, 0b111 << 5 | 0b11 << 17 | 0b11 << 19, 0);
        modify(PINMUX_B, 0b111 << 19, 0);
        for (bank, (clock, data)) in BANKS.iter().zip(Self::CLOCK.into_iter().zip(Self::DATA)) {
            modify(bank.output, 0, clock | data);
            modify(bank.input, clock | data, 0);
        }
        // 500 ns, the chips' rated 1 MHz clock.
        Self { half_period: spins_per_ms / 2_000 + 1 }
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
        spin(self.half_period);
    }
}
