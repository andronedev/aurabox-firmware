//! The recorder: the 3.5 mm input, and the microphone in the version with phone calls. `open`
//! and `close` are the one way to it. The order of the writes is that of the original firmware,
//! addresses in `docs/audio.md` and `docs/calls.md`.

use core::ptr::read_volatile;

use crate::registers::{
    CLOCKS, GATES, HEADPHONE, RECORDER, RECORDER_DIVIDER, RECORDER_PATH, clear, modify, read, set, write,
};
#[cfg(feature = "microphone")]
use crate::registers::MICROPHONE;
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

/// What `take` gives at once.
pub const TAKEN: usize = 64;

/// 11 ms of the input, 64 ms of the microphone.
#[unsafe(link_section = ".zeroed")]
static SAMPLES: Ring<i16, 512> = Ring::new(0);
/// 0 when it is closed.
static OPEN: Shared<u32> = Shared::new(0);
static PLACE: Shared<usize> = Shared::new(0);
/// Whether enough of the microphone waits: it comes by 32, and the radio takes by 30.
#[cfg(feature = "microphone")]
static IS_READY: Shared<bool> = Shared::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Source {
    /// Two channels, close to 44.1 kHz.
    Input = 1,
    /// One channel, close to 8 kHz.
    #[cfg(feature = "microphone")]
    Microphone = 2,
}

impl Source {
    /// Ticks of the clock for one sample, before its divider, and the rate wanted.
    const fn rate(self) -> (u32, u32) {
        match self {
            Self::Input => (256, 44_100),
            #[cfg(feature = "microphone")]
            Self::Microphone => (512, 8_000),
        }
    }

    const fn divider(self, clock: u32) -> u32 {
        let (ticks, rate) = self.rate();
        let wanted = ticks * rate;
        (clock * 1_000_000 + wanted / 2) / wanted
    }

    const fn hertz(self, clock: u32) -> u32 {
        clock * 1_000_000 / (self.rate().0 * self.divider(clock))
    }
}

pub fn is_open() -> bool {
    OPEN.get() != 0
}

#[cfg(feature = "microphone")]
pub fn has_microphone() -> bool {
    OPEN.get() == Source::Microphone as u32
}

/// To open while the sound is open: it knows the speed of the clock. Returns the real rate.
pub fn open(source: Source) -> u32 {
    const RESET: u32 = 1 << 22;
    const RECORDER_CLOCK: u32 = 1 << 23;
    close();
    let clock = crate::sound::CLOCK.get();
    SAMPLES.clear();
    PLACE.set(0);
    OPEN.set(source as u32);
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
    match source {
        Source::Input => clear(RECORDER_PATH, 3),
        #[cfg(feature = "microphone")]
        Source::Microphone => {
            set(MICROPHONE, 0x1000);
            modify(RECORDER_PATH, 0x14, 0x100);
        }
    }
    if read(RECORDER_PATH) & 0x40 == 0 {
        clear(HEADPHONE, 0x3FF);
        modify(RECORDER_PATH, 0x003E_0000, 0x40);
    }
    clear(CLOCKS, RECORDER_CLOCK);
    modify(CLOCKS, 0x0000_0FF0, (source.divider(clock) - 1) << 4);
    // 256 ticks for one sample, or 512.
    modify(CONVERTER, 0x1000, if source.rate().0 == 256 { 0x1000 } else { 0 });
    set(CLOCKS, RECORDER_CLOCK);
    match source {
        Source::Input => {
            /// Of 15, as in the original.
            const GAIN: u32 = 3;
            modify(RECORDER_PATH, 0x03C0_0000, 0x0C00_0000);
            clear(RECORDER_DIVIDER, 2);
            set(RECORDER, 0x4000);
            set(RECORDER_PATH, 0x2000_0000);
            modify(RECORDER_PATH, 0x1_E000, GAIN << 13);
        }
        #[cfg(feature = "microphone")]
        Source::Microphone => {
            /// Of 10, as in the calls of the original.
            const GAIN: u32 = 6;
            IS_READY.set(false);
            modify(RECORDER_PATH, 0x0940_0000, 0x0680_0000);
            set(RECORDER_DIVIDER, 2);
            modify(RECORDER, 0x4000, 0x8000);
            set(RECORDER_PATH, 0x4000_0000);
            modify(RECORDER_PATH, 0x1E00, GAIN << 10);
        }
    }
    source.hertz(clock)
}

/// Everything as before `open`, and the lock back.
pub fn close() {
    if !is_open() {
        return;
    }
    clear(RECORDER_PATH, 0x7000_0000);
    modify(RECORDER_PATH, 0x0C00_0000, 0x03C0_0000);
    modify(RECORDER_PATH, 0x100, 0x17);
    #[cfg(feature = "microphone")]
    clear(MICROPHONE, 0x1000);
    set(RECORDER_DIVIDER, 3);
    modify(CLOCKS, 0x1000, 0x0200_0000);
    clear(RECORDER, 1);
    set(GATES, 1 << 6);
    clear(BUFFERS_IN_USE, 1 << NUMBER);
    OPEN.set(0);
    crate::silence_microphone();
}

/// Called by the tick, every half millisecond: the buffer holds 8 pieces, a piece is 0.4 ms of
/// the input or 4 ms of the microphone.
pub(crate) fn listen() {
    let source = OPEN.get();
    if source == 0 {
        return;
    }
    let mut place = PLACE.get();
    for _ in 0..read(BUFFER_LEVELS) >> (4 * NUMBER) & 0xF {
        for word in place..place + PIECE {
            // SAFETY: inside of the buffer reserved for the recorder.
            let value = unsafe { read_volatile((BUFFER + 4 * word) as *const u32) };
            let (first, second) = (value as i16, (value >> 16) as i16);
            if source == Source::Input as u32 {
                // Left and right, for one speaker.
                SAMPLES.push(((i32::from(first) + i32::from(second)) >> 1) as i16);
            } else {
                SAMPLES.push(first);
                SAMPLES.push(second);
            }
        }
        place = (place + PIECE) % WORDS;
    }
    PLACE.set(place);
}

/// The next samples of the input, as bytes, once there are enough of them.
pub fn take(bytes: &mut [u8; 2 * TAKEN]) -> bool {
    if SAMPLES.len() < TAKEN {
        return false;
    }
    for pair in bytes.as_chunks_mut().0 {
        *pair = SAMPLES.pop().unwrap_or(0).to_le_bytes();
    }
    true
}

/// The next sample of the microphone. What waits for too long is dropped: a call has no use
/// for old sound.
#[cfg(feature = "microphone")]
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
