//! The flash chip, read only: no command that writes or erases exists here.

use crate::pins::PINMUX_A;
use crate::registers::{clear, modify, read, set, write};

const CONTROL: usize = 0x4A_0000;
const STATUS: usize = 0x4A_0004;
const COUNT: usize = 0x4A_000C;
const SEND_BY_DMA: usize = 0x4A_0010;
const RECEIVE_BY_DMA: usize = 0x4A_0014;
const SEND: usize = 0x4A_0018;
const RECEIVE: usize = 0x4A_001C;

const DONE: u32 = 1 << 8;
const READ: u8 = 0x03;

mod control {
    pub const RECEIVE: u32 = 1;
    pub const SEND: u32 = 1 << 1;
    pub const SELECT: u32 = 1 << 5;
    /// Clock and mode of the boot ROM's own reader (0x0E18).
    pub const START: u32 = 0x1352;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Silent;

fn wait() -> Result<(), Silent> {
    for _ in 0..200_000 {
        if read(STATUS) & DONE != 0 {
            return Ok(());
        }
    }
    Err(Silent)
}

fn receive() -> Result<[u8; 4], Silent> {
    set(CONTROL, control::RECEIVE);
    write(COUNT, 4);
    wait()?;
    let word = read(RECEIVE);
    clear(CONTROL, control::RECEIVE);
    Ok(word.to_le_bytes())
}

/// The same register sequence as `tools/flash_reader.c`, which read the whole chip twice.
pub fn read_into(address: u32, out: &mut [u8]) -> Result<(), Silent> {
    let (old_control, old_pins) = (read(CONTROL), read(PINMUX_A));
    write(CONTROL, control::START);
    // The original driver leaves DMA selected after a large read.
    write(SEND_BY_DMA, 0);
    write(RECEIVE_BY_DMA, 0);
    modify(PINMUX_A, 0x3300, 0x2200);

    let result = (|| {
        let [_, high, middle, low] = address.to_be_bytes();
        set(CONTROL, control::SELECT | control::SEND);
        for byte in [READ, high, middle, low] {
            write(COUNT, 1);
            write(SEND, byte.into());
            wait()?;
        }
        clear(CONTROL, control::SEND);
        for part in out.chunks_mut(4) {
            part.copy_from_slice(&receive()?[..part.len()]);
        }
        Ok(())
    })();

    clear(CONTROL, control::SELECT);
    set(CONTROL, control::SEND);
    write(PINMUX_A, old_pins);
    write(CONTROL, old_control);
    result
}
