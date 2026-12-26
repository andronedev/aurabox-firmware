//! Bluetooth host stack of the box, without the registers of its radio.
//!
//! The box is a speaker (A2DP sink, AVRCP) with a serial port (SPP) and a private
//! channel for the home. It has no hands-free profile and refuses every voice link:
//! nothing here can carry a microphone, unless it is built with `calls`.
#![cfg_attr(not(test), no_std)]

pub mod avdtp;
pub mod avrcp;
#[cfg(feature = "calls")]
pub mod calls;
pub mod hci;
pub mod host;
mod l2cap;
mod queue;
pub mod rfcomm;
mod sdp;
pub mod wire;

pub use host::{App, Event, Host, LinkId, Settings};

/// As on the wire: least significant byte first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Address(pub [u8; 6]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkKey(pub [u8; 16]);
