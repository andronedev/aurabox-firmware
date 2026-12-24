//! Decoders for the audio formats received over Bluetooth, in fixed point: the ARM926 has no FPU.
//!
//! The box has a single driver, so everything comes out in mono: the channels are mixed as early
//! as the format allows, which saves half of the filterbank work.
#![cfg_attr(not(test), no_std)]

mod bits;
mod fixed;
pub mod sbc;

/// What a successful call has read and written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// Bytes of input used.
    pub consumed: usize,
    /// Mono samples written at the start of the output.
    pub samples: usize,
    pub sample_rate: u32,
}

/// Why nothing was decoded. The decoder stays usable: give it the next packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not the format expected, or damaged beyond use.
    Invalid,
    /// The data stops before the end of the frame.
    Truncated,
    Checksum,
    /// A valid stream, of a kind this decoder does not handle.
    Unsupported,
    OutputTooSmall,
}
