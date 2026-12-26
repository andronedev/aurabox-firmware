//! The hardware of the box: an Anyka AK1052C and what is wired to it. Read from the
//! boot ROM and from the original firmware; `docs/hardware.md` tells what has been
//! seen working.
#![cfg_attr(not(test), no_std)]

pub mod link;
pub mod ring;
mod shared;

#[cfg(target_arch = "arm")]
mod registers;
#[cfg(target_arch = "arm")]
pub mod clock;
#[cfg(target_arch = "arm")]
pub mod cpu;
#[cfg(target_arch = "arm")]
pub mod flash;
#[cfg(target_arch = "arm")]
pub mod inputs;
#[cfg(target_arch = "arm")]
pub mod leds;
#[cfg(all(target_arch = "arm", feature = "microphone"))]
pub mod microphone;
#[cfg(target_arch = "arm")]
pub mod pins;
#[cfg(target_arch = "arm")]
pub mod power;
#[cfg(target_arch = "arm")]
pub mod radio;
#[cfg(target_arch = "arm")]
pub mod rescue;
#[cfg(target_arch = "arm")]
pub mod sound;
#[cfg(target_arch = "arm")]
pub mod time;
#[cfg(target_arch = "arm")]
mod uart;

#[cfg(target_arch = "arm")]
pub use registers::silence_microphone;

/// Never reached: the build turns a panic into an unknown instruction.
#[cfg(target_arch = "arm")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
