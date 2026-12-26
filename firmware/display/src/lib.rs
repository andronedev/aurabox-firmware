//! The Aurabox's 10x10 screen: an eight-colour canvas and the serial protocol of
//! the three SM1640 drivers.
#![cfg_attr(not(test), no_std)]

mod canvas;
mod sm1640;
pub mod text;

pub use canvas::{Canvas, Color, Packed, SIZE};
pub use sm1640::{Brightness, CHIPS, Frame, GRIDS, Lines, Sm1640};
