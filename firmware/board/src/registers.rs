//! Every register is written here, so that one rule holds for all of them: nothing
//! can switch the microphone or the recorder on. Built with `microphone`, the rule holds
//! as long as `microphone::open` has not been called.

use core::ptr::{read_volatile, write_volatile};

pub const CLOCKS: usize = 0x40_0008;
pub const GATES: usize = 0x40_000C;
pub const HEADPHONE: usize = 0x40_005C;
pub const RECORDER_PATH: usize = 0x40_0068;
pub const MICROPHONE: usize = 0x40_006C;
/// The recorder itself. Nothing is written there without a microphone.
pub const RECORDER: usize = 0x49_0000;
pub const RECORDER_DIVIDER: usize = 0x40_0028;

/// Forces the bits of the microphone, of its amplifier, of its paths and of the
/// recording converters to what the original firmware leaves when it does not record.
#[inline(always)]
const fn without_microphone(address: usize, value: u32) -> u32 {
    match address {
        MICROPHONE => value & !0x0000_1000,
        RECORDER_PATH => value & !0x7C00_0140 | 0x03C0_0017,
        HEADPHONE => value & !0x0000_C000,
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

#[cfg_attr(not(feature = "microphone"), inline(always))]
#[cfg_attr(feature = "microphone", inline(never))]
pub fn write(address: usize, value: u32) {
    #[cfg(feature = "microphone")]
    if crate::microphone::is_open() {
        // SAFETY: as below.
        return unsafe { write_volatile(address as *mut u32, value) };
    }
    if address == RECORDER_DIVIDER || address & !0xFFFF == RECORDER {
        return;
    }
    // SAFETY: only called with register addresses, from this crate, which gives each
    // register one owner or masks interrupts around it.
    unsafe { write_volatile(address as *mut u32, without_microphone(address, value)) }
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
        value ^ without_microphone(address, value)
    })
}
