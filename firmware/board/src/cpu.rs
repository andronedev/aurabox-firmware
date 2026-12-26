//! The ARM926 itself: caches, memory map, interrupts. Its control registers cannot be
//! reached from Thumb code, which the rest of the program may be.

use core::arch::{asm, global_asm};

use crate::registers::{GATES, clear, read, set, write};
use crate::shared::Shared;
use crate::{rescue, sound, time, uart};

/// The original firmware leaves the caches off before USB boot, which makes code
/// in RAM several times slower. The data cache would need the memory map.
#[instruction_set(arm::a32)]
#[inline(never)]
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

/// USB boot leaves the processor at 60 MHz, half of what its clock allows: too little for
/// music. The clock of the peripherals does not change. `Registers::restore` goes back.
pub fn full_speed() {
    const FULL: u32 = 1 << 15;
    set(CLOCK, FULL);
}

/// Sections of 1 MB. The table ends after the RAM: nothing else is ever addressed,
/// and what follows it in memory is used for something else.
const SECTIONS: *mut u32 = 0x80_4000 as *mut u32;
/// The first MB of RAM in pages of 4 KB.
const PAGES: *mut u32 = 0x80_0400 as *mut u32;
const RAM: u32 = 0x80_0000;
const RAM_PAGES: u32 = 0x28;
/// Buffers that the hardware reads and writes by itself.
const SHARED_PAGE: u32 = 0x27;

const CACHED: u32 = 0b11 << 2;

/// Same addresses as before, with the caches working on code and data.
#[instruction_set(arm::a32)]
#[inline(never)]
pub fn enable_caches() {
    const SECTION: u32 = 0b11 << 10 | 1 << 4 | 0b10;
    const PAGE_TABLE: u32 = 1 << 4 | 0b01;
    const PAGE: u32 = 0xFF << 4 | 0b10;
    const NO_ACCESS: u32 = 0;
    // SAFETY: both tables are in RAM kept free for them by the linker script, and the
    // map is the identity: nothing moves when it comes into force.
    unsafe {
        for section in 0..16 {
            SECTIONS.add(section).write_volatile(NO_ACCESS);
        }
        SECTIONS.write_volatile(SECTION | CACHED);
        SECTIONS.add(4).write_volatile(4 << 20 | SECTION);
        SECTIONS.add(8).write_volatile(PAGES as u32 | PAGE_TABLE);
        for page in 0..256 {
            let caching = if page == SHARED_PAGE { 0 } else { CACHED };
            let entry = if page < RAM_PAGES { RAM + (page << 12) | PAGE | caching } else { NO_ACCESS };
            PAGES.add(page as usize).write_volatile(entry);
        }
        asm!(
            "mcr p15, 0, {table}, c2, c0, 0",
            "mcr p15, 0, {rights}, c3, c0, 0",
            "mcr p15, 0, {zero}, c7, c10, 4",
            "mcr p15, 0, {zero}, c7, c7, 0",
            "mcr p15, 0, {zero}, c8, c7, 0",
            "mrc p15, 0, {control}, c1, c0, 0",
            "orr {control}, {control}, #0x1000",
            "orr {control}, {control}, #0x5",
            "mcr p15, 0, {control}, c1, c0, 0",
            "nop",
            "nop",
            table = in(reg) SECTIONS,
            rights = in(reg) 0b01,
            zero = in(reg) 0,
            control = out(reg) _,
            options(nostack),
        );
    }
}

/// Writes everything back to the RAM and goes back to the state USB boot expects.
#[instruction_set(arm::a32)]
#[inline(never)]
pub fn disable_caches() {
    // SAFETY: the data cache is emptied to the RAM before it is switched off, with
    // interrupts masked by the caller, so nothing can come back into it.
    unsafe {
        asm!(
            "2: mrc p15, 0, apsr_nzcv, c7, c14, 3",
            "bne 2b",
            "mcr p15, 0, {zero}, c7, c10, 4",
            "mrc p15, 0, {control}, c1, c0, 0",
            "bic {control}, {control}, #0x1000",
            "bic {control}, {control}, #0x5",
            "mcr p15, 0, {control}, c1, c0, 0",
            "mcr p15, 0, {zero}, c7, c7, 0",
            "mcr p15, 0, {zero}, c8, c7, 0",
            zero = in(reg) 0,
            control = out(reg) _,
            options(nostack),
        );
    }
}

const NORMAL: usize = 0x40_0034;
const FAST: usize = 0x40_0038;
const SYSTEM_LINE: u32 = 1 << 10;
const UART_LINE: u32 = 1 << 2;

/// The boot ROM sends exceptions to the RAM: these words are branches.
const UNKNOWN_VECTOR: *mut u32 = 0x80_0004 as *mut u32;
const NO_CODE_VECTOR: *mut u32 = 0x80_000C as *mut u32;
const NO_MEMORY_VECTOR: *mut u32 = 0x80_0010 as *mut u32;
const NORMAL_VECTOR: *mut u32 = 0x80_0018 as *mut u32;
const FAST_VECTOR: *mut u32 = 0x80_001C as *mut u32;

const STACK: usize = 480;

global_asm!(
    ".section .text.interrupts, \"ax\"",
    ".arm",
    "normal_interrupt:",
    "sub lr, lr, #4",
    "push {{r0-r3, r12, lr}}",
    "bl {normal}",
    "cmp r0, #0",
    "ldmeq sp!, {{r0-r3, r12, pc}}^",
    // The program hangs: does not go back to it.
    "ldr r1, [sp, #20]",
    "add sp, sp, #24",
    "mov r0, #4",
    "b abandon",
    "fast_interrupt:",
    "sub lr, lr, #4",
    "push {{r0-r3, r12, lr}}",
    "bl {fast}",
    "ldm sp!, {{r0-r3, r12, pc}}^",
    // Each mode has its own stack pointer. Comes back in the mode it was called in.
    ".type set_interrupt_stacks, %function",
    "set_interrupt_stacks:",
    "mrs r2, cpsr",
    "bic r3, r2, #0x1F",
    "orr r3, r3, #0xC0",
    "orr r12, r3, #0x12",
    "msr cpsr_c, r12",
    "mov sp, r0",
    "orr r12, r3, #0x11",
    "msr cpsr_c, r12",
    "mov sp, r1",
    "msr cpsr_c, r2",
    "bx lr",
    ".section .stacks, \"aw\", %nobits",
    ".balign 8",
    ".space {stack}",
    "normal_stack:",
    ".space {stack}",
    "fast_stack:",
    ".text",
    normal = sym normal_interrupt,
    fast = sym fast_interrupt,
    stack = const STACK,
);

unsafe extern "C" {
    #[link_name = "normal_interrupt"]
    static NORMAL_ENTRY: u32;
    #[link_name = "fast_interrupt"]
    static FAST_ENTRY: u32;
    #[link_name = "normal_stack"]
    static NORMAL_STACK: u32;
    #[link_name = "fast_stack"]
    static FAST_STACK: u32;
    fn set_interrupt_stacks(normal: *const u32, fast: *const u32);
}

/// Interrupts of the radio since the last tick, and times there were too many.
static IN_A_ROW: Shared<u32> = Shared::new(0);
static STORMS: Shared<u32> = Shared::new(0);
/// In half a millisecond the radio cannot send more than a few messages.
const STORM: u32 = 500;

/// Every half millisecond. Returns whether to abandon the program.
extern "C" fn normal_interrupt() -> u32 {
    if time::take_tick() {
        IN_A_ROW.set(0);
        sound::feed();
        #[cfg(feature = "microphone")]
        crate::microphone::listen();
        uart::tick();
    }
    rescue::is_hung().into()
}

/// The radio has sent something. If this never ends, the tick goes on alone.
extern "C" fn fast_interrupt() {
    IN_A_ROW.add(1);
    if IN_A_ROW.get() > STORM {
        listen_to_uart(false);
        STORMS.add(1);
    }
    uart::receive();
}

/// Times the interrupt of the radio had to be given up.
pub fn storms() -> u32 {
    STORMS.get()
}

const NORMAL_OFF: u32 = 0x80;
const FAST_OFF: u32 = 0x40;

#[instruction_set(arm::a32)]
#[inline(never)]
fn mask(clear: u32, set: u32) -> u32 {
    let old: u32;
    // SAFETY: only the interrupt bits change.
    unsafe {
        asm!(
            "mrs {old}, cpsr",
            "bic {new}, {old}, {clear}",
            "orr {new}, {new}, {set}",
            "msr cpsr_c, {new}",
            old = out(reg) old,
            new = out(reg) _,
            clear = in(reg) clear,
            set = in(reg) set,
            options(nostack),
        );
    }
    old
}

/// Runs a few register accesses that the interrupt of the radio must not cut.
#[inline(always)]
pub(crate) fn without_fast<T>(act: impl FnOnce() -> T) -> T {
    let old = mask(0, FAST_OFF);
    let result = act();
    mask(FAST_OFF & !old, 0);
    result
}

fn branch(from: *mut u32, to: *const u32) -> u32 {
    let distance = (to as i32 - from as i32 - 8) >> 2;
    0xEA00_0000 | distance as u32 & 0x00FF_FFFF
}

/// The interrupts of USB boot, to give back.
pub struct Interrupts {
    normal: u32,
    fast: u32,
    mask: u32,
}

impl Interrupts {
    /// Takes them over, all off. To call before the caches are on: the processor
    /// reads the vectors from the RAM.
    pub fn install() -> Self {
        let mask = mask(0, NORMAL_OFF | FAST_OFF);
        let old = Self { normal: read(NORMAL), fast: read(FAST), mask };
        write(NORMAL, 0);
        write(FAST, 0);
        // SAFETY: the vectors belong to the program that runs, and both stacks are
        // reserved above. The addresses are only taken, never read.
        unsafe {
            UNKNOWN_VECTOR.write_volatile(branch(UNKNOWN_VECTOR, &raw const rescue::UNKNOWN_INSTRUCTION));
            NO_CODE_VECTOR.write_volatile(branch(NO_CODE_VECTOR, &raw const rescue::NO_CODE));
            NO_MEMORY_VECTOR.write_volatile(branch(NO_MEMORY_VECTOR, &raw const rescue::NO_MEMORY));
            NORMAL_VECTOR.write_volatile(branch(NORMAL_VECTOR, &raw const NORMAL_ENTRY));
            FAST_VECTOR.write_volatile(branch(FAST_VECTOR, &raw const FAST_ENTRY));
            set_interrupt_stacks(&raw const NORMAL_STACK, &raw const FAST_STACK);
        }
        old
    }

    /// Starts the tick, which everything else counts on: returns whether it works.
    pub fn start(&self) -> bool {
        const TRIES: u32 = 4_000_000;
        time::start_tick();
        write(NORMAL, SYSTEM_LINE);
        mask(NORMAL_OFF | FAST_OFF, 0);
        (0..TRIES).any(|_| time::now() > 1)
    }

    /// To call before the caches are off. Interrupts stay masked.
    pub fn stop(&self) {
        mask(0, NORMAL_OFF | FAST_OFF);
        time::stop_tick();
    }

    pub fn give_back(self) {
        write(NORMAL, self.normal);
        write(FAST, self.fast);
        mask(NORMAL_OFF | FAST_OFF, self.mask & (NORMAL_OFF | FAST_OFF));
    }
}

const CLOCK: usize = 0x40_0004;

/// The registers that the boot ROM needs as it left them to answer over USB again.
pub struct Registers([u32; 7]);

const FOR_THE_ROM: [usize; 7] = [CLOCK, GATES, 0x41_0000, 0x41_0020, 0x41_0028, 0x41_002C, 0x43_6000];

impl Registers {
    pub fn save() -> Self {
        Self(FOR_THE_ROM.map(read))
    }

    pub fn restore(self) {
        for (address, value) in FOR_THE_ROM.into_iter().zip(self.0) {
            write(address, value);
        }
    }
}

/// Leaves the program for the code at this address.
#[instruction_set(arm::a32)]
#[inline(never)]
pub(crate) fn jump(address: u32) -> ! {
    // SAFETY: nothing of the program is used again.
    unsafe { asm!("bx {address}", address = in(reg) address, options(noreturn, nostack)) }
}

/// Lets the radio interrupt the program as soon as it sends something.
pub(crate) fn listen_to_uart(on: bool) {
    if on { set(FAST, UART_LINE) } else { clear(FAST, UART_LINE) }
}

/// Sleeps until the next interrupt, at most half a millisecond.
#[instruction_set(arm::a32)]
#[inline(never)]
pub fn wait() {
    // SAFETY: the tick always ends the wait.
    unsafe { asm!("mcr p15, 0, {zero}, c7, c0, 4", zero = in(reg) 0, options(nostack, preserves_flags)) }
}
