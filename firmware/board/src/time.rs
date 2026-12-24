//! Time: a blocking countdown for programs that do nothing else, and the tick that
//! runs everything in the others. Both use timer 1, so not at the same time.

use crate::registers::{clear, modify, read, set, write};
use crate::shared::Shared;

const TIMER: usize = 0x40_0018;
const TIMER_MHZ: u32 = 26;
const LOAD_AND_START: u32 = 0b11 << 26;
const ACKNOWLEDGE: u32 = 1 << 28;

/// Timer 2 counts down from the most it can hold, to measure how long things take.
const STOPWATCH: usize = 0x40_001C;
const STOPWATCH_NOW: usize = 0x40_0104;
const LONGEST: u32 = (1 << 26) - 1;

const SYSTEM_EVENTS: usize = 0x40_004C;
const TICK_ENABLE: u32 = 1 << 1;
const TICK_DONE: u32 = 1 << 17;

/// The 26 MHz countdown used by the boot ROM's own delay (0x03BC).
pub(crate) struct Countdown(());

impl Countdown {
    /// At most 2.5 s.
    pub fn start(us: u32) -> Self {
        write(TIMER, ACKNOWLEDGE);
        write(TIMER, us * TIMER_MHZ);
        modify(TIMER, 0, LOAD_AND_START);
        Self(())
    }

    pub fn running(&self) -> bool {
        read(TIMER) & 1 << 29 == 0
    }
}

/// Only while the tick is stopped.
pub fn delay_ms(ms: u32) {
    for _ in 0..ms {
        let millisecond = Countdown::start(1_000);
        while millisecond.running() {}
    }
}

const TICKS_PER_MS: u32 = 2;
static TICKS: Shared<u32> = Shared::new(0);
static MILLISECONDS: Shared<u32> = Shared::new(0);

/// Starts the tick. Interrupts still have to be let in.
pub(crate) fn start_tick() {
    write(TIMER, ACKNOWLEDGE);
    write(TIMER, 1_000 / TICKS_PER_MS * TIMER_MHZ);
    set(TIMER, LOAD_AND_START);
    set(SYSTEM_EVENTS, TICK_ENABLE);
    write(STOPWATCH, LONGEST);
    set(STOPWATCH, LOAD_AND_START);
}

pub(crate) fn stop_tick() {
    clear(SYSTEM_EVENTS, TICK_ENABLE);
    write(TIMER, ACKNOWLEDGE);
    write(STOPWATCH, ACKNOWLEDGE);
}

/// Whether this interrupt is a tick, which is then counted.
pub(crate) fn take_tick() -> bool {
    let is_tick = read(SYSTEM_EVENTS) & TICK_DONE != 0;
    if is_tick {
        set(TIMER, ACKNOWLEDGE);
        let ticks = TICKS.get().wrapping_add(1);
        TICKS.set(ticks);
        if ticks % TICKS_PER_MS == 0 {
            MILLISECONDS.add(1);
        }
    }
    is_tick
}

/// Milliseconds since the tick started. Starts again from 0 after 49 days.
pub fn now() -> u32 {
    MILLISECONDS.get()
}

/// Waits while interrupts keep working.
pub fn wait_ms(ms: u32) {
    wait_until(ms, || false);
}

/// Waits for something, for a limited time. Returns whether it came.
pub fn wait_until(ms: u32, mut done: impl FnMut() -> bool) -> bool {
    let start = TICKS.get();
    loop {
        if done() {
            return true;
        }
        if TICKS.get().wrapping_sub(start) > ms * TICKS_PER_MS {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Measures up to 2.5 s.
#[derive(Clone, Copy)]
pub struct Stopwatch(u32);

impl Stopwatch {
    pub fn start() -> Self {
        Self(read(STOPWATCH_NOW) & LONGEST)
    }

    pub fn microseconds(self) -> u32 {
        (self.0.wrapping_sub(read(STOPWATCH_NOW)) & LONGEST) / TIMER_MHZ
    }
}
