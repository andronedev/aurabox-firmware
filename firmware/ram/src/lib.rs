//! What the RAM programs share: the registers of the Anyka AK1052C, read from the
//! boot ROM and the original firmware.
#![no_std]

use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};

use display::{CHIPS, Lines};
use sensors::{BUTTONS, Button};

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

/// Clock pins of chips 0, 1 and 2, then their data pins: 6, 49, 38 and 50, 48, 1.
const CLOCK_A: u32 = 1 << 6;
const CLOCK_B: u32 = 1 << (49 - 32) | 1 << (38 - 32);
const DATA_0_B: u32 = 50 - 32;
const DATA_1_B: u32 = 48 - 32;
const DATA_2_A: u32 = 1;
const DATA_A: u32 = 1 << DATA_2_A;
const DATA_B: u32 = 1 << DATA_0_B | 1 << DATA_1_B;

/// Free for a program to leave its results in, for `tools/run_ram.py`.
pub const REPORT: usize = 0x80_FF00;

fn modify(address: usize, clear: u32, set: u32) {
    // SAFETY: only called with the register addresses above, by the single thread that runs here.
    unsafe { write_volatile(address as *mut u32, read_volatile(address as *const u32) & !clear | set) }
}

/// The 26 MHz countdown used by the boot ROM's own delay (0x03BC).
struct Countdown(());

impl Countdown {
    /// At most 2.5 s.
    fn start(us: u32) -> Self {
        // SAFETY: the timer register, which nothing else uses once the ROM has called us.
        unsafe {
            write_volatile(TIMER as *mut u32, 1 << 28);
            write_volatile(TIMER as *mut u32, us * TIMER_MHZ);
        }
        modify(TIMER, 0, 0b11 << 26);
        Self(())
    }

    fn running(&self) -> bool {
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

fn read(address: usize) -> u32 {
    // SAFETY: only called with register addresses, which can be read freely.
    unsafe { read_volatile(address as *const u32) }
}

const PINS_19_AND_42: usize = 0x40_0098;
const PINS_20_21_AND_24: usize = 0x40_009C;
const PINS_0_TO_31: usize = 0x40_00BC;

/// High when the box is plugged in, as the original firmware reads it (`0x803510`).
pub fn plugged_in() -> bool {
    read(PINS_19_AND_42) >> 23 & 1 == 1
}

/// One bit per button, in the order of `BUTTONS`. USB boot has already made them inputs.
pub fn pressed_buttons() -> u8 {
    let is_pressed = |button: Button| {
        let bank = if button.gpio == 20 { PINS_20_21_AND_24 } else { PINS_0_TO_31 };
        (read(bank) >> button.gpio & 1 == 1) == button.pressed
    };
    BUTTONS.iter().enumerate().fold(0, |mask, (i, button)| mask | u8::from(is_pressed(*button)) << i)
}

const CONVERTER_POWER: usize = 0x40_0008;
const CONVERTER_START: usize = 0x40_0064;
const CONVERTER_RESULT: usize = 0x40_0070;
const CONVERTER_INPUTS: usize = 0x40_0094;
const CONVERTER_DONE: u32 = 1 << 30;

/// The slow converter of the battery and the thermistor. It is not the one of the
/// microphone, which no program here may touch. USB boot has already set it up
/// (application `0x8B0354`).
fn convert(input: u32) -> u32 {
    modify(CONVERTER_POWER, 0, 1 << 3);
    modify(CONVERTER_INPUTS, 1, input);
    modify(CONVERTER_START, 0, 1 << 10);
    for _ in 0..0x1_0000 {
        if read(CONVERTER_RESULT) & CONVERTER_DONE != 0 {
            break;
        }
    }
    modify(CONVERTER_RESULT, CONVERTER_DONE, 0);
    let result = read(CONVERTER_RESULT);
    modify(CONVERTER_INPUTS, input, 1);
    modify(CONVERTER_POWER, 1 << 3, 0);
    result
}

/// As the original stage 1 does in `0x8033F4`.
pub fn battery_mv() -> u32 {
    (convert(0x142) >> 10 & 0x3FF) * 4_500 >> 10
}

/// As the original stage 1 does in `0x803450`.
pub fn thermistor_mv() -> u32 {
    (convert(0x20) & 0x3FF) * 3_300 >> 10
}

/// How many times a pin register can be written in a millisecond.
fn pin_writes_per_ms() -> u32 {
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

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
