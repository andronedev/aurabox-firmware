//! Real power off, restart, and a new start of the program from the flash.

use crate::{clock, cpu};
use crate::registers::{GATES, clear, modify, read, set, write};
use crate::time;

const SUPPLY: usize = 0x40_008C;
const POWER_OFF: u32 = 0x80;

/// Written by `start/load.s` when it has put the program in RAM.
const ORIGIN: *const u32 = 0x80_3EC0 as *const u32;
const FROM_FLASH: u32 = u32::from_le_bytes(*b"FLSH");
/// Survives a new start of the program, not a power off.
const CRASHES: *mut u32 = 0x80_3EBC as *mut u32;
const CRASH_TAG: u32 = 0xC4A5_0000;
const MOST_CRASHES: u32 = 3;

/// Whether the box started this program by itself. Otherwise a computer did, over USB:
/// nothing is written to the flash then, and the end gives the box back to the boot ROM.
pub fn is_installed() -> bool {
    // SAFETY: RAM kept for this by the linker script.
    unsafe { ORIGIN.read_volatile() == FROM_FLASH }
}

/// The sequence of the original application, which only uses it unplugged. The tick has
/// to be stopped.
pub fn off() -> ! {
    modify(SUPPLY, 0x400, 0x800);
    clear(SUPPLY, 0x200);
    loop {
        clock::put(clock::CONTROL, clock::get(clock::CONTROL) | POWER_OFF);
        time::delay_ms(6);
        set(SUPPLY, 0x31);
    }
}

/// As the original application restarts: through the boot ROM. Plugged in, it charges
/// until the power button is pressed; otherwise it switches off. Caches off, no interrupts.
pub fn restart() -> ! {
    write(GATES, read(GATES) | 0xFFFF_0000);
    write(GATES, read(GATES) & !0xFFFF_0000);
    write(0x41_002C, 0);
    cpu::jump(0)
}

/// After a crash: the program again, fresh from the flash. A restart when that does not
/// help. Caches off, no interrupts.
pub fn start_again() -> ! {
    const LOAD: u32 = 0x80_3EC4;
    // SAFETY: RAM kept for this by the linker script.
    let count = unsafe {
        let old = CRASHES.read_volatile();
        let count = if old & 0xFFFF_0000 == CRASH_TAG { (old & 0xFFFF) + 1 } else { 1 };
        CRASHES.write_volatile(CRASH_TAG | count);
        count
    };
    if count > MOST_CRASHES {
        forget_crashes();
        restart()
    }
    cpu::jump(LOAD)
}

pub fn forget_crashes() {
    // SAFETY: as above.
    unsafe { CRASHES.write_volatile(0) }
}
