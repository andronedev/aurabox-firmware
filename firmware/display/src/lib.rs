//! The Aurabox's 10x10 screen: a colour frame, its reduction to on/off LEDs,
//! and the serial protocol of the three SM1640 drivers.
#![cfg_attr(not(test), no_std)]

mod canvas;
mod sm1640;

pub use canvas::{Canvas, LEVELS, Rgb, SIZE};
pub use sm1640::{Brightness, CHIPS, ChipData, GRIDS, Lines, Sm1640};
