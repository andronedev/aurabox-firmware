//! The Bluetooth controller, a Realtek RTL8761AT: reset, speed, and the patch it
//! needs at every start. The patch is Realtek's: it is read from the box's own
//! flash, where the original firmware keeps it, and is not part of this program.

use crate::link::{Framer, kind};
use crate::flash::{Flash, Tries};
use crate::uart::{self, Speed};
use crate::{pins, time};

/// The longest packet of the link, without its kind: 1021 bytes of data and a header.
const PACKET: usize = 1025;

const PATCH: u32 = 0x0C_6490;
const PATCH_LENGTH: usize = 19_060;
const CONFIG: u32 = 0x0C_6450;
const CONFIG_LENGTH: usize = 64;
const CONFIG_START: [u8; 4] = [0x55, 0xAB, 0x23, 0x87];
/// Where the address of the box goes in the configuration, low byte first.
const CONFIG_ADDRESS: usize = 0x3A;
/// The address in the settings of the original firmware, high byte first.
const ADDRESS: u32 = 0x1C_05F4;
const PIECE: usize = 252;
const LAST: u8 = 0x80;

const RESET: &[u8] = &[0x03, 0x0C, 0];
const READ_VERSION: &[u8] = &[0x01, 0x10, 0];
/// 921600 bauds, in Realtek's code.
const SET_SPEED: &[u8] = &[0x17, 0xFC, 4, 0x04, 0x60, 0, 0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It does not answer after its reset.
    Silent,
    /// The flash does not answer, or does not hold the patch where it should.
    NoPatch,
}

/// What was seen during the start, for the log.
#[derive(Clone, Copy, Debug, Default)]
pub struct Start {
    /// Version of the controller before its patch: answer to Read Local Version.
    pub version: [u8; 9],
    pub speed_answered: bool,
    pub flash: Tries,
    /// Pieces of the patch the controller has acknowledged.
    pub pieces: u8,
    /// The first piece that was refused, with the status given.
    pub refused: Option<(u8, u8)>,
    pub milliseconds: u32,
}

pub struct Radio {
    framer: Framer<PACKET>,
}

fn pause(ms: u32, meanwhile: &mut dyn FnMut()) {
    time::wait_until(ms, || {
        meanwhile();
        false
    });
}

impl Default for Radio {
    fn default() -> Self {
        Self::new()
    }
}

impl Radio {
    pub const fn new() -> Self {
        Self { framer: Framer::new() }
    }

    /// Resets the controller and makes it ready for its first HCI command. Takes
    /// about two seconds, during which `meanwhile` is called again and again.
    /// Interrupts have to be running.
    pub fn start(&mut self, seen: &mut Start, meanwhile: &mut dyn FnMut()) -> Result<(), Fault> {
        let begin = time::now();
        pins::set_radio(false);
        uart::open(Speed::Slow);
        self.framer.reset();
        pause(100, meanwhile);
        pins::set_radio(true);
        pause(500, meanwhile);

        let mut answer = [0; 16];
        self.ask(RESET, 200, &mut answer, meanwhile).ok_or(Fault::Silent)?;
        if let Some(length) = self.ask(READ_VERSION, 200, &mut answer, meanwhile)
            && length == 14
        {
            seen.version.copy_from_slice(&answer[5..14]);
        }
        seen.speed_answered = self.ask(SET_SPEED, 100, &mut answer, meanwhile).is_some();
        time::wait_until(20, uart::is_idle);
        pause(50, meanwhile);
        uart::set_speed(Speed::Fast);
        self.send_patch(seen, meanwhile)?;
        pause(1_100, meanwhile);
        while uart::pop().is_some() {}
        self.framer.reset();
        seen.milliseconds = time::now() - begin;
        Ok(())
    }

    /// Whether the controller still answers. Loses what else it says meanwhile.
    pub fn answers(&mut self) -> bool {
        self.ask(READ_VERSION, 300, &mut [0; 16], &mut || ()).is_some()
    }

    /// Everything stops, and a phone sees the box go.
    pub fn stop(&mut self) {
        uart::close();
        pins::set_radio(false);
    }

    fn send_patch(&mut self, seen: &mut Start, meanwhile: &mut dyn FnMut()) -> Result<(), Fault> {
        let mut config = [0; CONFIG_LENGTH];
        let mut address = [0; 6];
        let flash = Flash::open(&mut seen.flash).map_err(|_| Fault::NoPatch)?;
        flash.read(CONFIG, &mut config).map_err(|_| Fault::NoPatch)?;
        flash.read(ADDRESS, &mut address).map_err(|_| Fault::NoPatch)?;
        if config[..4] != CONFIG_START {
            return Err(Fault::NoPatch);
        }
        address.reverse();
        config[CONFIG_ADDRESS..].copy_from_slice(&address);

        const LENGTH: usize = PATCH_LENGTH + CONFIG_LENGTH;
        for (index, start) in (0..LENGTH).step_by(PIECE).enumerate() {
            let length = PIECE.min(LENGTH - start);
            let is_last = start + length == LENGTH;
            let index = index as u8 | if is_last { LAST } else { 0 };
            let mut command = [0; 4 + PIECE];
            command[..4].copy_from_slice(&[0x20, 0xFC, length as u8 + 1, index]);
            let data = &mut command[4..4 + length];
            let from_patch = length.min(PATCH_LENGTH.saturating_sub(start));
            let (patch, rest) = data.split_at_mut(from_patch);
            if !patch.is_empty() {
                flash.read(PATCH + start as u32, patch).map_err(|_| Fault::NoPatch)?;
            }
            let place = (start + from_patch).saturating_sub(PATCH_LENGTH);
            rest.copy_from_slice(&config[place..place + rest.len()]);

            // The original waits 40 ms whatever happens, and goes on.
            let mut answer = [0; 16];
            if let Some(length) = self.ask(&command[..4 + length], 40, &mut answer, meanwhile) {
                match answer[5] {
                    0 if length >= 6 => seen.pieces += 1,
                    status if seen.refused.is_none() => seen.refused = Some((index, status)),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Sends a command and waits for its answer, copied with its event header.
    /// Returns how long it is.
    fn ask(
        &mut self,
        command: &[u8],
        ms: u32,
        answer: &mut [u8; 16],
        meanwhile: &mut dyn FnMut(),
    ) -> Option<usize> {
        const COMMAND_COMPLETE: u8 = 0x0E;
        self.send(kind::COMMAND, command);
        let mut found = None;
        time::wait_until(ms, || {
            meanwhile();
            self.receive(|kind, packet| {
                if kind == kind::EVENT && packet[0] == COMMAND_COMPLETE && packet.get(3..5) == command.get(..2) {
                    let length = packet.len().min(answer.len());
                    answer[..length].copy_from_slice(&packet[..length]);
                    found = Some(length);
                }
            });
            found.is_some()
        });
        found
    }

    /// Gives the next packet received, if one is whole. Returns whether there was one.
    pub fn receive(&mut self, take: impl FnOnce(u8, &[u8])) -> bool {
        while let Some(byte) = uart::pop() {
            if let Some((kind, packet)) = self.framer.push(byte) {
                take(kind, packet);
                return true;
            }
        }
        false
    }

    /// Room for the longest packet.
    pub fn can_send(&self) -> bool {
        uart::room() > PACKET
    }

    fn send(&mut self, kind: u8, packet: &[u8]) {
        uart::push(&[kind]);
        uart::push(packet);
    }

    /// Part of a packet, after its kind. The caller has checked `can_send`.
    #[inline]
    pub fn send_byte(&mut self, byte: u8) {
        uart::push(&[byte]);
    }

    pub fn is_idle(&self) -> bool {
        uart::is_idle()
    }

    /// Bytes lost, and bytes that belonged to no packet.
    pub fn faults(&self) -> (u32, u32) {
        (uart::lost(), self.framer.skipped)
    }

    pub fn port(&self) -> [u32; 4] {
        uart::state()
    }
}
