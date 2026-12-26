//! Every register is written here, so that two rules hold for all of them. Nothing can switch
//! the microphone on: only a program built with `microphone` can, while `recorder::open` has it.
//! And nothing can switch the recorder on, but `recorder::open`.

use core::ptr::{read_volatile, write_volatile};

pub const CLOCKS: usize = 0x40_0008;
pub const GATES: usize = 0x40_000C;
pub const HEADPHONE: usize = 0x40_005C;
pub const RECORDER_PATH: usize = 0x40_0068;
pub const MICROPHONE: usize = 0x40_006C;
/// The recorder itself.
pub const RECORDER: usize = 0x49_0000;
pub const RECORDER_DIVIDER: usize = 0x40_0028;

/// Forces the microphone, its amplifier and its paths to what the original firmware leaves
/// when it does not use them.
const fn without_microphone(address: usize, value: u32) -> u32 {
    match address {
        MICROPHONE => value & !0x0000_1000,
        RECORDER_PATH => value & !0x4000_0100 | 0x14,
        HEADPHONE => value & !0x0000_8000,
        _ => value,
    }
}

/// The same for the 3.5 mm input and the converters of the recorder.
const fn without_recorder(address: usize, value: u32) -> u32 {
    match address {
        RECORDER_PATH => value & !0x3C00_0040 | 0x03C0_0003,
        HEADPHONE => value & !0x0000_4000,
        CLOCKS => value & !0x0000_1000 | 0x0200_0000,
        GATES => value | 0x0000_0040,
        _ => value,
    }
}

#[inline(always)]
pub fn read(address: usize) -> u32 {
    // SAFETY: only called with register addresses, whose reading changes nothing.
    unsafe { read_volatile(address as *const u32) }
}

/// What a register may receive now, or nothing.
#[inline(always)]
fn allowed(address: usize, value: u32) -> Option<u32> {
    #[cfg(feature = "microphone")]
    if crate::recorder::has_microphone() {
        return Some(value);
    }
    let value = without_microphone(address, value);
    if crate::recorder::is_open() {
        return Some(value);
    }
    let is_recorder = address == RECORDER_DIVIDER || address & !0xFFFF == RECORDER;
    (!is_recorder).then_some(without_recorder(address, value))
}

#[inline(never)]
pub fn write(address: usize, value: u32) {
    if let Some(value) = allowed(address, value) {
        // SAFETY: only called with register addresses, from this crate, which gives each
        // register one owner or masks interrupts around it.
        unsafe { write_volatile(address as *mut u32, value) }
    }
}

/// Clears bits, then sets others, in one write.
#[inline(always)]
pub fn modify(address: usize, clear: u32, set: u32) {
    write(address, read(address) & !clear | set);
}

#[inline(always)]
pub fn set(address: usize, bits: u32) {
    modify(address, 0, bits);
}

#[inline(always)]
pub fn clear(address: usize, bits: u32) {
    modify(address, bits, 0);
}

/// Forces the microphone off whatever ran before. Returns the bits that were not in
/// their place, one register per value.
pub fn silence_microphone() -> [u32; 3] {
    [MICROPHONE, RECORDER_PATH, HEADPHONE].map(|address| {
        let value = read(address);
        write(address, value);
        value ^ allowed(address, value).unwrap_or(value)
    })
}
