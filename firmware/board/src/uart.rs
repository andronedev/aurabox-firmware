//! UART0, where the radio is. The hardware moves bytes between the port and two
//! buffers of 128 bytes in RAM; without flow control, the one for reception is full
//! in 1.4 ms.

use core::cell::UnsafeCell;
use core::ptr::{read_volatile, write_volatile};

use crate::cpu;
use crate::link::{BUFFER, Reception, arrived};
use crate::pins::{PINMUX_A, PINMUX_B};
use crate::registers::{GATES, clear, modify, read, set, write};
use crate::ring::Ring;
use crate::shared::Shared;

const PORT: usize = 0x43_6000;
const CONTROL: usize = PORT;
const STATUS: usize = PORT + 4;
const COUNTS: usize = PORT + 8;
const RECEPTION: usize = PORT + 12;

mod control {
    pub const ENABLED: u32 = 1 << 21 | 1 << 22;
    pub const QUIET_ENABLED: u32 = 1 << 23;
    pub const RESTART_SENDING: u32 = 1 << 28;
    pub const RESTART_RECEPTION: u32 = 1 << 29;
    pub const PREPARE_RECEPTION: u32 = 1 << 30;
}

mod status {
    pub const QUIET: u32 = 1 << 2;
    /// Cleared by writing them.
    pub const EVENTS: u32 = 1 << 1 | QUIET | 1 << 3 | 1 << 30;
    pub const SEND: u32 = 1 << 16;
    pub const IDLE: u32 = 1 << 19;
    pub const INTERRUPTS: u32 = 0x14C0_0000;
}

/// The buffers the boot ROM gives to this port.
const SEND_BUFFER: usize = 0x82_7100;
const RECEIVE_BUFFER: usize = 0x82_7180;
const SEND_NUMBER: u32 = 6;
const RECEIVE_NUMBER: u32 = 7;
const HALF: usize = BUFFER / 2;

const BUFFERS: usize = 0x41_0000;
const BUFFER_USERS: usize = 0x41_0028;
const BUFFERS_IN_USE: usize = 0x41_002C;
const BUFFER_LEVELS: usize = 0x41_0030;

#[derive(Clone, Copy)]
pub enum Speed {
    /// What the radio speaks after its reset.
    Slow = 0x207,
    /// 921600 bauds, the most the original firmware uses.
    Fast = 0x40,
}

// Outside of the program's memory, which has no room to spare: `open` prepares them.
#[unsafe(link_section = ".lines")]
static RECEIVED: Ring<u8, ROOM> = Ring::new(0);
/// 44 ms of the radio at its fastest.
const ROOM: usize = 4096;
#[unsafe(link_section = ".sent")]
static TO_SEND: Ring<u8, 2048> = Ring::new(0);
static IS_OPEN: Shared<bool> = Shared::new(false);
static LAST_WORD: Shared<usize> = Shared::new(0);
/// Bytes lost because the program did not read them in time.
static LOST: Shared<u32> = Shared::new(0);

/// Modes of a buffer.
const EMPTY: u32 = 0;
const FULL: u32 = 3;

fn set_buffer(number: u32, mode: u32) {
    const APPLY: u32 = 1 << 11;
    let value = read(BUFFERS) & 0xFFFF_087F | number << 7 | mode << 12 | APPLY;
    write(BUFFERS, value);
    write(BUFFERS, value & !APPLY);
}

/// 2 when a buffer is full.
fn level(number: u32) -> u32 {
    read(BUFFER_LEVELS) >> ((number - 4) * 2) & 3
}

pub fn open(speed: Speed) {
    const GPIO_31: u32 = 0b111 << 3;
    const CLOCK: u32 = 1 << 3;
    const RESET: u32 = 1 << 19;
    const THRESHOLD: u32 = 7;
    close();
    modify(PINMUX_A, 0x0060_0000, 0x00A0_0000);
    clear(PINMUX_B, GPIO_31);
    clear(GATES, CLOCK);
    set(GATES, RESET);
    clear(GATES, RESET);
    write(CONTROL, control::RESTART_SENDING | control::RESTART_RECEPTION | control::ENABLED | speed as u32);
    modify(BUFFER_USERS, 0xF << 10 | 0xF << 14, (SEND_NUMBER - 4) << 10 | (RECEIVE_NUMBER - 4) << 14);
    set_buffer(SEND_NUMBER, EMPTY);
    set_buffer(RECEIVE_NUMBER, EMPTY);
    set(BUFFERS_IN_USE, 1 << SEND_NUMBER | 1 << RECEIVE_NUMBER);
    set(CONTROL, control::PREPARE_RECEPTION);
    set(CONTROL, control::QUIET_ENABLED);
    set(STATUS, status::INTERRUPTS);
    clear(RECEPTION, 0x1F);
    set(RECEPTION, 0x820 | THRESHOLD);
    clear(RECEPTION, 0x20);
    LAST_WORD.set(reception().1.word);
    RECEIVED.clear();
    TO_SEND.clear();
    IS_OPEN.set(true);
    cpu::listen_to_uart(true);
}

/// Both sides have to change together, while nothing is sent.
pub fn set_speed(speed: Speed) {
    cpu::without_fast(|| {
        let restart = control::RESTART_SENDING | control::RESTART_RECEPTION;
        write(CONTROL, restart | control::QUIET_ENABLED | control::ENABLED | speed as u32);
        set(STATUS, 0x1440_0000);
        LAST_WORD.set(reception().1.word);
    });
}

/// The pins are given up too: the boot ROM talks on this port when it takes over.
pub fn close() {
    cpu::listen_to_uart(false);
    IS_OPEN.set(false);
    clear(CONTROL, 1 << 21);
    clear(PINMUX_A, 0b111 << 21);
}

/// The status register too, to acknowledge only what has been seen.
fn reception() -> (u32, Reception) {
    loop {
        let status = read(STATUS);
        let counts = read(COUNTS);
        // Going quiet changes the last word: both have to be read on the same side of it.
        if (read(STATUS) ^ status) & status::QUIET == 0 && read(COUNTS) == counts {
            let reception = Reception {
                is_quiet: status & status::QUIET != 0,
                word: (counts >> 13 & 0x1F) as usize,
                rest: (counts >> 23 & 3) as usize,
            };
            return (status, reception);
        }
    }
}

/// Takes what the radio has sent. Never runs twice at the same time.
pub(crate) fn receive() {
    if !IS_OPEN.get() {
        return;
    }
    let (status, now) = reception();
    if status & status::EVENTS != 0 {
        // As the original does: the value read, which clears the events it holds.
        write(STATUS, status);
    }
    let last = LAST_WORD.get();
    LAST_WORD.set(now.word);
    let (first, second) = arrived(last, now);
    if first.is_empty() && level(RECEIVE_NUMBER) == 2 {
        set_buffer(RECEIVE_NUMBER, EMPTY);
    }
    for range in [first, second] {
        for place in range.clone().step_by(4) {
            // SAFETY: inside of the buffer of this port, always read by words: this is
            // how the hardware learns that a half is free.
            let word = unsafe { read_volatile((RECEIVE_BUFFER + place) as *const u32) };
            for byte in word.to_le_bytes().into_iter().take(range.end - place) {
                if !RECEIVED.push(byte) {
                    LOST.add(1);
                }
            }
        }
    }
}

struct Chunk(UnsafeCell<[u32; BUFFER / 4]>);
// SAFETY: only used by `send`, which only the tick calls.
unsafe impl Sync for Chunk {}
/// Written before it is read.
#[cfg_attr(target_arch = "arm", unsafe(link_section = ".page"))]
static CHUNK: Chunk = Chunk(UnsafeCell::new([0; BUFFER / 4]));

pub(crate) fn tick() {
    if IS_OPEN.get() {
        // The port says nothing when a message fills its last word: look by ourselves.
        cpu::without_fast(receive);
        send();
    }
}

fn send() {
    if TO_SEND.is_empty() || read(STATUS) & status::IDLE == 0 {
        return;
    }
    // SAFETY: the tick is the only caller and does not interrupt itself.
    let chunk = unsafe { &mut *CHUNK.0.get() };
    let mut length = 0;
    while length < BUFFER
        && let Some(byte) = TO_SEND.pop()
    {
        let place = length % 4 * 8;
        let word = &mut chunk[length / 4];
        *word = if place == 0 { byte.into() } else { *word | u32::from(byte) << place };
        length += 1;
    }
    cpu::without_fast(|| set_buffer(SEND_NUMBER, EMPTY));
    // Writing the last word of a half gives it to the hardware, so it is always written.
    let halves = length.div_ceil(HALF);
    for (i, word) in chunk[..halves * HALF / 4].iter().enumerate() {
        // SAFETY: inside of the buffer of this port, which is idle.
        unsafe { write_volatile((SEND_BUFFER + 4 * i) as *mut u32, *word) };
    }
    cpu::without_fast(|| {
        set_buffer(SEND_NUMBER, FULL);
        set(CONTROL, control::RESTART_SENDING);
        let kept = read(STATUS) & 0xFFFF_000F & !status::EVENTS;
        write(STATUS, kept | (length as u32) << 4 | status::SEND);
    });
}

pub fn pop() -> Option<u8> {
    RECEIVED.pop()
}

pub fn room() -> usize {
    TO_SEND.room()
}

/// The caller has checked that there is room.
pub fn push(bytes: &[u8]) {
    for byte in bytes {
        TO_SEND.push(*byte);
    }
}

pub fn is_idle() -> bool {
    TO_SEND.is_empty() && read(STATUS) & status::IDLE != 0
}

pub fn lost() -> u32 {
    LOST.get()
}

/// What the port and its buffers say, for the log.
pub fn state() -> [u32; 4] {
    [read(CONTROL), read(STATUS), read(COUNTS), read(BUFFER_LEVELS)]
}
