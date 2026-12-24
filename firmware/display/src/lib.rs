//! The Aurabox's 10x10 screen: a colour canvas, its reduction to on/off LEDs,
//! and the serial protocol of the three SM1640 drivers.
#![cfg_attr(not(test), no_std)]

mod canvas;
mod sm1640;

pub use canvas::{Canvas, Rgb, SHADES, SIZE};
pub use sm1640::{Brightness, CHIPS, Frame, GRIDS, Lines, Sm1640};
