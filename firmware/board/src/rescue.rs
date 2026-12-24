//! A safety net: a program that crashes or hangs is abandoned, and who started it goes
//! on, to tell what happened and give the box back.

use core::arch::global_asm;

use crate::shared::Shared;
use crate::time;

/// Longest silence of a program that works, in milliseconds.
const PATIENCE: u32 = 10_000;

/// Why a program was abandoned.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Also what the build makes of a panic.
    UnknownInstruction = 1,
    /// It went where there is no code.
    Lost = 2,
    /// It read or wrote where there is no memory.
    BadAddress = 3,
    /// It has not called `alive` for too long.
    Hung = 4,
}

pub const TRAIL: usize = 12;

pub struct Crash {
    pub cause: Cause,
    /// The instruction, or up to two after it.
    pub place: u32,
    /// What looks like return addresses on its stack, the last call first.
    pub trail: [u32; TRAIL],
}

global_asm!(
    ".section .text.rescue, \"ax\"",
    ".arm",
    // Runs the function in r0 with the argument in r1. Returns 0, or the cause of a crash.
    ".type guarded, %function",
    "guarded:",
    "push {{r4-r11, lr}}",
    "sub sp, sp, #4",
    "ldr r2, =rescue",
    "mrs r3, cpsr",
    "stm r2, {{r3, sp}}",
    "mov r2, r0",
    "mov r0, r1",
    "blx r2",
    "mov r0, #0",
    "b 2f",
    "unknown_instruction:",
    "mov r0, #1",
    "b 1f",
    "no_code:",
    "mov r0, #2",
    "b 1f",
    "no_memory:",
    "mov r0, #3",
    "1: mov r1, lr",
    // The cause in r0, the place in r1, from the mode of any exception.
    ".global abandon",
    "abandon:",
    "ldr r2, =rescue",
    "ldr r3, [r2]",
    "orr r3, r3, #0xC0",
    "msr cpsr_c, r3",
    "str r1, [r2, #8]",
    "str sp, [r2, #12]",
    "ldr sp, [r2, #4]",
    "2: add sp, sp, #4",
    "pop {{r4-r11, pc}}",
    ".ltorg",
    ".section .bss.rescue, \"aw\", %nobits",
    ".balign 4",
    // The mode and the stack to come back to, the place of the crash, the stack it left.
    "rescue: .space 16",
    ".text",
);

unsafe extern "C" {
    fn guarded(program: *const (), with: *mut ()) -> u32;
    #[link_name = "rescue"]
    static RESCUE: [u32; 4];
    #[link_name = "unknown_instruction"]
    pub(crate) static UNKNOWN_INSTRUCTION: u32;
    #[link_name = "no_code"]
    pub(crate) static NO_CODE: u32;
    #[link_name = "no_memory"]
    pub(crate) static NO_MEMORY: u32;
}

static IS_GUARDED: Shared<bool> = Shared::new(false);
static ALIVE: Shared<u32> = Shared::new(0);

/// For a program to say that it goes on.
pub fn alive() {
    ALIVE.set(time::now());
}

pub(crate) fn is_hung() -> bool {
    IS_GUARDED.get() && time::now().wrapping_sub(ALIVE.get()) > PATIENCE
}

/// Runs a program. After a crash the interrupts are off, and what the program was
/// using is as it left it: `code` tells where its instructions are.
pub fn guard<T>(program: extern "C" fn(&mut T), with: &mut T, code: core::ops::Range<u32>) -> Option<Crash> {
    alive();
    IS_GUARDED.set(true);
    // SAFETY: the function gets the argument it expects, and a crash comes back here
    // with the stack as it was.
    let cause = unsafe { guarded(program as *const (), (&raw mut *with).cast()) };
    IS_GUARDED.set(false);
    let cause = match cause {
        0 => return None,
        1 => Cause::UnknownInstruction,
        2 => Cause::Lost,
        3 => Cause::BadAddress,
        _ => Cause::Hung,
    };
    // SAFETY: written by `abandon`, just before.
    let [_, top, place, mut stack] = unsafe { (&raw const RESCUE).read_volatile() };
    let mut trail = [0; TRAIL];
    let mut length = 0;
    while length < TRAIL && stack < top && stack.is_multiple_of(4) && top - stack < 0x4000 {
        // SAFETY: inside of the stack the program was using.
        let value = unsafe { (stack as *const u32).read_volatile() };
        if code.contains(&value) {
            trail[length] = value;
            length += 1;
        }
        stack += 4;
    }
    Some(Crash { cause, place, trail })
}
