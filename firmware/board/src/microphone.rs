//! The microphone, for calls only: `open` and `close` are the one way to it. The order of the
//! writes is that of the original firmware, addresses in `docs/calls.md`.

use core::ptr::read_volatile;

use crate::registers::{
    CLOCKS, GATES, HEADPHONE, MICROPHONE, RECORDER, RECORDER_DIVIDER, RECORDER_PATH, clear, modify, read, set, write,
};
use crate::ring::Ring;
use crate::shared::Shared;

const START: usize = 0x40_0058;
const CONVERTER: usize = 0x40_0064;
const BUFFER_LEVELS: usize = 0x41_0010;
const BUFFER_USERS: usize = 0x41_0020;
const BUFFERS_IN_USE: usize = 0x41_002C;

/// The third buffer: the port of the radio and the converter have the others. The recorder
/// fills it by pieces, and reading a piece frees it.
const NUMBER: u32 = 2;
const BUFFER: usize = 0x82_7400;
const WORDS: usize = 128;
const PIECE: usize = 16;

/// 32 ms.
#[unsafe(link_section = ".zeroed")]
static SAMPLES: Ring<i16, 256> = Ring::new(0);
static IS_OPEN: Shared<bool> = Shared::new(false);
static PLACE: Shared<usize> = Shared::new(0);
/// Whether enough waits: the recorder gives by 32, and the radio takes by 30.
static IS_READY: Shared<bool> = Shared::new(false);

pub fn is_open() -> bool {
    IS_OPEN.get()
}

/// Close to 8 kHz, in 65536ths of it.
pub const fn step(clock: u32) -> u32 {
    let hertz = clock * 1_000_000 / (512 * divider(clock));
    (hertz << 13) / 1_000
}

const fn divider(clock: u32) -> u32 {
    (clock * 1_000 + 2_048) / 4_096
}

/// To open while the sound is open: it knows the speed of the clock. Returns `step`.
pub fn open() -> u32 {
    const RESET: u32 = 1 << 22;
    const RECORDER_CLOCK: u32 = 1 << 23;
    /// Of 10, as in the calls of the original.
    const GAIN: u32 = 6;
    let clock = crate::sound::CLOCK.get();
    SAMPLES.clear();
    PLACE.set(0);
    IS_READY.set(false);
    IS_OPEN.set(true);
    clear(GATES, 1 << 6);
    set(GATES, RESET);
    clear(GATES, RESET);
    modify(CLOCKS, 0x0280_0000, 0x0000_0FF0);
    set(CLOCKS, 0x0080_1000);
    clear(RECORDER_DIVIDER, 3);
    clear(START, 0x0400_0000);
    write(RECORDER, 0x4003);
    crate::cpu::without_fast(|| {
        modify(BUFFER_USERS, 0x1F, 0x10 | NUMBER * 4);
        set(BUFFERS_IN_USE, 1 << NUMBER);
    });
    set(MICROPHONE, 0x1000);
    modify(RECORDER_PATH, 0x14, 0x100);
    if read(RECORDER_PATH) & 0x40 == 0 {
        clear(HEADPHONE, 0x3FF);
        modify(RECORDER_PATH, 0x003E_0000, 0x40);
    }
    clear(CLOCKS, RECORDER_CLOCK);
    modify(CLOCKS, 0x0000_0FF0, (divider(clock) - 1) << 4);
    clear(CONVERTER, 0x1000);
    set(CLOCKS, RECORDER_CLOCK);
    // One channel.
    modify(RECORDER_PATH, 0x0940_0000, 0x0680_0000);
    set(RECORDER_DIVIDER, 2);
    modify(RECORDER, 0x4000, 0x8000);
    set(RECORDER_PATH, 0x4000_0000);
    modify(RECORDER_PATH, 0x1E00, GAIN << 10);
    step(clock)
}

/// Everything as before `open`, and the lock back.
pub fn close() {
    if !is_open() {
        return;
    }
    clear(RECORDER_PATH, 0x4000_0000);
    modify(RECORDER_PATH, 0x0C00_0000, 0x03C0_0000);
    modify(RECORDER_PATH, 0x100, 0x14);
    clear(MICROPHONE, 0x1000);
    set(RECORDER_DIVIDER, 3);
    modify(CLOCKS, 0x1000, 0x0200_0000);
    clear(RECORDER, 1);
    set(GATES, 1 << 6);
    clear(BUFFERS_IN_USE, 1 << NUMBER);
    IS_OPEN.set(false);
    crate::silence_microphone();
}

/// Called by the tick, every half millisecond: a piece is 4 ms, the buffer 8 pieces.
pub(crate) fn listen() {
    if !IS_OPEN.get() {
        return;
    }
    if read(BUFFER_LEVELS) >> (4 * NUMBER) & 0xF == 0 {
        return;
    }
    let place = PLACE.get();
    for word in place..place + PIECE {
        // SAFETY: inside of the buffer reserved for the recorder.
        let value = unsafe { read_volatile((BUFFER + 4 * word) as *const u32) };
        SAMPLES.push(value as i16);
        SAMPLES.push((value >> 16) as i16);
    }
    PLACE.set((place + PIECE) % WORDS);
}

/// The next sample. What waits for too long is dropped: a call has no use for old sound.
pub fn pop() -> Option<i16> {
    const LEAST: usize = 64;
    const MOST: usize = 160;
    if !IS_READY.get() && SAMPLES.len() < LEAST {
        return None;
    }
    if SAMPLES.len() > MOST {
        while SAMPLES.len() > LEAST {
            SAMPLES.pop();
        }
    }
    let sample = SAMPLES.pop();
    IS_READY.set(sample.is_some());
    sample
}
