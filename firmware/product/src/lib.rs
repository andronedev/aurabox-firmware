//! What the box does, without the registers it does it with: buttons, standby,
//! phones, scenes, and the commands of the original application and of the home.
#![cfg_attr(not(test), no_std)]

#[cfg(feature = "calls")]
mod calls;
mod beat;
pub mod clock;
pub mod control;
pub mod hearing;
pub mod kept;
pub mod menu;
pub mod phones;
pub mod press;
pub mod product;
pub mod scenes;
pub mod song;

pub use product::{Action, Power, Product};
