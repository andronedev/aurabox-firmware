//! The flash chip, read only: no command that writes or erases exists here.

use crate::pins::PINMUX_A;
use crate::registers::{clear, modify, read, set, write};
use crate::time::Stopwatch;

const CONTROL: usize = 0x4A_0000;
const STATUS: usize = 0x4A_0004;
const COUNT: usize = 0x4A_000C;
const SEND_BY_DMA: usize = 0x4A_0010;
const RECEIVE_BY_DMA: usize = 0x4A_0014;
const SEND: usize = 0x4A_0018;
const RECEIVE: usize = 0x4A_001C;

const DONE: u32 = 1 << 8;
const READ: u8 = 0x03;

/// What the original boot code starts with, and where.
const TAG: [u8; 8] = *b"SUPERNNC";
const TAG_ADDRESS: u32 = 0x20;
/// Microseconds left to the chip between two steps, one value for each try.
const PAUSES: [u32; 6] = [1, 1, 1, 10, 100, 1_000];

mod control {
    pub const RECEIVE: u32 = 1;
    pub const SEND: u32 = 1 << 1;
    pub const SELECT: u32 = 1 << 5;
    /// Clock and mode of the boot ROM's own reader (0x0E18).
    pub const START: u32 = 0x1352;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Silent;

/// The first answers of the chip, for the log.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tries {
    pub count: u32,
    /// The start of the last answer that was not the expected one.
    pub wrong: u32,
}

/// The chip, with its pins: given back when dropped.
pub struct Flash {
    old_control: u32,
    old_pins: u32,
    pause: u32,
}

fn pause(us: u32) {
    let start = Stopwatch::start();
    while start.microseconds() < us {}
}

impl Flash {
    /// The box answers zeros to the first command after USB boot, and well to the next
    /// ones: nothing is trusted before a known text has been read. The tick has to run.
    pub fn open(tries: &mut Tries) -> Result<Self, Silent> {
        let mut flash = Self { old_control: read(CONTROL), old_pins: read(PINMUX_A), pause: 0 };
        write(CONTROL, control::START);
        // The original driver leaves DMA selected after a large read.
        write(SEND_BY_DMA, 0);
        write(RECEIVE_BY_DMA, 0);
        modify(PINMUX_A, 0x3300, 0x2200);
        for pause in PAUSES {
            flash.pause = pause;
            tries.count += 1;
            let mut tag = [0; TAG.len()];
            let result = flash.read(TAG_ADDRESS, &mut tag);
            if result.is_ok() && tag == TAG {
                return Ok(flash);
            }
            tries.wrong = u32::from_be_bytes([tag[0], tag[1], tag[2], tag[3]]);
        }
        Err(Silent)
    }

    /// The same register sequence as `tools/flash_reader.c`, which read the whole chip twice.
    pub fn read(&self, address: u32, out: &mut [u8]) -> Result<(), Silent> {
        pause(self.pause);
        set(CONTROL, control::SELECT | control::SEND);
        let result = self.exchange(address, out);
        clear(CONTROL, control::SELECT);
        set(CONTROL, control::SEND);
        result
    }

    fn exchange(&self, address: u32, out: &mut [u8]) -> Result<(), Silent> {
        let [_, high, middle, low] = address.to_be_bytes();
        for byte in [READ, high, middle, low] {
            write(COUNT, 1);
            write(SEND, byte.into());
            self.wait()?;
        }
        clear(CONTROL, control::SEND);
        for part in out.chunks_mut(4) {
            set(CONTROL, control::RECEIVE);
            write(COUNT, 4);
            self.wait()?;
            part.copy_from_slice(&read(RECEIVE).to_le_bytes()[..part.len()]);
            clear(CONTROL, control::RECEIVE);
        }
        Ok(())
    }

    fn wait(&self) -> Result<(), Silent> {
        pause(self.pause);
        for _ in 0..200_000 {
            if read(STATUS) & DONE != 0 {
                return Ok(());
            }
        }
        Err(Silent)
    }
}

impl Drop for Flash {
    fn drop(&mut self) {
        write(PINMUX_A, self.old_pins);
        write(CONTROL, self.old_control);
    }
}
