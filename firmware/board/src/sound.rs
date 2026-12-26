//! The converter and the amplifier of the speaker. The order of the writes is that
//! of the original firmware, addresses in `docs/audio.md`: the output is brought up
//! and down by slow ramps, which only stay silent while the amplifier is off.

use core::ptr::write_volatile;

use crate::registers::{
    CLOCKS, GATES, HEADPHONE, MICROPHONE, RECORDER_PATH, clear, modify, read, set, silence_microphone, write,
};
use crate::ring::Ring;
use crate::shared::Shared;
use crate::{pins, time};

const DIVIDER: usize = 0x40_0010;
const START: usize = 0x40_0058;
const CONVERTER: usize = 0x40_0064;
const PORT: usize = 0x48_0000;
const PORT_FORMAT: usize = 0x48_0004;
const SUPPLY: usize = 0x40_008C;
const SUPPLY_SWITCH: usize = 0x40_0094;

const BUFFERS: usize = 0x41_0000;
const BUFFER_LEVELS: usize = 0x41_0010;
const BUFFER_USERS: usize = 0x41_0020;
const BUFFERS_IN_USE: usize = 0x41_002C;

/// 128 stereo frames of 32 bits, given to the converter by blocks of 16. The first
/// buffer, which the original uses, also holds those of the radio's port here.
const NUMBER: u32 = 1;
const BUFFER: usize = 0x82_7200;
const WORDS: usize = 128;
const BLOCK: usize = 16;
const BLOCKS: u32 = (WORDS / BLOCK) as u32;

/// 46 ms at 44.1 kHz.
pub const ROOM: usize = 2048;
#[unsafe(link_section = ".zeroed")]
static SAMPLES: Ring<i16, ROOM> = Ring::new(0);
static IS_FEEDING: Shared<bool> = Shared::new(false);
static PLACE: Shared<usize> = Shared::new(0);
/// Repeated when there is nothing to play: a jump would be heard.
static LAST: Shared<i16> = Shared::new(0);
/// Blocks given to the converter, and those that had to be made up.
static GIVEN: Shared<u32> = Shared::new(0);
static MISSING: Shared<u32> = Shared::new(0);
static IS_HEARD: Shared<bool> = Shared::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The converter does not take what it is given.
    Stuck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    /// Close to 44.1 kHz.
    Cd,
    /// Close to 48 kHz.
    Video,
    /// Close to 16 kHz, for the ramps.
    Ramp,
}

/// Samples of the converter for one sample of sound, by the number of the setting.
const OVERSAMPLING: [u32; 8] = [256, 272, 264, 248, 240, 136, 128, 120];

/// The clock of the converter in MHz. The original's formula gives 120 after USB boot,
/// but the box took samples twice as fast (seen on 2026-12-25): `open` measures it.
pub(crate) static CLOCK: Shared<u32> = Shared::new(SLOW_CLOCK);
const SLOW_CLOCK: u32 = 120;
const FAST_CLOCK: u32 = 240;

impl Rate {
    /// Number of the oversampling, and divider: what the original would choose.
    fn dividers(self) -> (u32, u32) {
        match (self, CLOCK.get() == FAST_CLOCK) {
            (Self::Cd, false) => (1, 10),
            (Self::Video, false) => (3, 10),
            (Self::Ramp, false) => (5, 55),
            (Self::Cd, true) => (1, 20),
            (Self::Video, true) => (6, 39),
            (Self::Ramp, true) => (1, 55),
        }
    }

    /// Its real value, once the sound is open.
    pub fn hertz(self) -> u32 {
        let (oversampling, divider) = self.dividers();
        let divider = OVERSAMPLING[oversampling as usize] * divider;
        (CLOCK.get() * 1_000_000 + divider / 2) / divider
    }
}

/// Blocks waiting in the buffer.
fn level() -> u32 {
    read(BUFFER_LEVELS) >> (4 * NUMBER) & 0xF
}

/// Called by the tick, every half millisecond: the buffer lasts 2.6 ms or more.
pub(crate) fn feed() {
    if !IS_FEEDING.get() {
        return;
    }
    let mut place = PLACE.get();
    for _ in level()..BLOCKS - 1 {
        if SAMPLES.is_empty() && IS_HEARD.get() {
            MISSING.add(1);
        }
        let mut last = LAST.get();
        for word in place..place + BLOCK {
            last = SAMPLES.pop().unwrap_or(last);
            let sample = u32::from(last as u16);
            // SAFETY: inside of the buffer reserved for the converter.
            unsafe { write_volatile((BUFFER + 4 * word) as *mut u32, sample << 16 | sample) };
        }
        LAST.set(last);
        GIVEN.add(1);
        place = (place + BLOCK) % WORDS;
    }
    PLACE.set(place);
}

mod path {
    pub const CONVERTER_TO_HEADPHONE: u32 = 0x2000;
    pub const RAMP: u32 = 0x4000;
    pub const RAMP_SWITCH: u32 = 0x2000;
    pub const RAMP_LEVEL: u32 = 0x003E_0000;
    pub const OUTPUT_STAGE: u32 = 0xE004_0000;
    pub const POWER_DOWN: u32 = 0xC00;
}

pub struct Sound {
    /// Blocks taken in 20 ms at the lowest rate: 20 or 40 depending on the clock.
    speed: u32,
}

impl Sound {
    /// Brings the output up in silence: about 200 ms. The amplifier stays off.
    pub fn open() -> Result<Self, Fault> {
        const CONVERTER_SUPPLY: u32 = 1 << 29;
        const CONVERTER_SUPPLY_SWITCH: u32 = 1 << 17;
        pins::set_amplifier(false);
        silence_microphone();
        if read(SUPPLY_SWITCH) & CONVERTER_SUPPLY_SWITCH == 0 {
            set(SUPPLY_SWITCH, CONVERTER_SUPPLY_SWITCH);
            time::wait_ms(5);
        }
        if read(SUPPLY) & CONVERTER_SUPPLY == 0 {
            set(SUPPLY, CONVERTER_SUPPLY);
            time::wait_ms(5);
        }
        clear(HEADPHONE, path::CONVERTER_TO_HEADPHONE);

        start_converter();
        reserve_buffer();
        let mut this = Self { speed: 0 };
        this.raise_output()?;
        this.set_rate(Rate::Cd)?;
        set(HEADPHONE, path::CONVERTER_TO_HEADPHONE);
        this.restart(0)?;
        Ok(this)
    }

    pub fn speed(&self) -> u32 {
        self.speed
    }

    /// Silences the output and brings it down: about 200 ms.
    pub fn close(self) -> Result<(), Fault> {
        pins::set_amplifier(false);
        time::wait_ms(20);
        SAMPLES.clear();
        self.finish()?;
        clear(HEADPHONE, path::CONVERTER_TO_HEADPHONE);
        let lowered = self.lower_output();
        clear(CONVERTER, 0x2000);
        clear(PORT, 1);
        modify(CLOCKS, 0x0020_0000, 0x0400_0000);
        set(DIVIDER, 0x200);
        set(GATES, 0x20);
        clear(BUFFERS_IN_USE, 1 << NUMBER);
        const NO_BUFFER: u32 = 0x1C << 5;
        modify(BUFFER_USERS, 0x3E0, NO_BUFFER);
        lowered
    }

    pub fn set_amplifier(&self, on: bool) {
        pins::set_amplifier(on);
        IS_HEARD.set(on);
    }

    /// Changes the rate: stops for a moment, best done in silence.
    pub fn change_rate(&self, rate: Rate) -> Result<(), Fault> {
        let is_heard = IS_HEARD.get();
        IS_HEARD.set(false);
        let done = self.finish().and_then(|()| self.set_rate(rate)).and_then(|()| self.restart(0));
        IS_HEARD.set(is_heard);
        done
    }

    pub fn room(&self) -> usize {
        SAMPLES.room()
    }

    /// Returns how many samples there was room for.
    pub fn push(&self, samples: &[i16]) -> usize {
        samples.iter().take_while(|sample| SAMPLES.push(**sample)).count()
    }

    /// Blocks played, and those missing among them.
    pub fn counters(&self) -> (u32, u32) {
        (GIVEN.get(), MISSING.get())
    }

    /// Begins a stream, with a value to repeat until samples come.
    fn restart(&self, value: i16) -> Result<(), Fault> {
        if !time::wait_until(20, || level() == 0) {
            return Err(Fault::Stuck);
        }
        clear(PORT, 2);
        set(PORT, 2);
        PLACE.set(0);
        LAST.set(value);
        IS_FEEDING.set(true);
        Ok(())
    }

    /// Plays what is waiting, then stops feeding the converter, which keeps its last value.
    fn finish(&self) -> Result<(), Fault> {
        let played = time::wait_until(200, || SAMPLES.is_empty());
        IS_FEEDING.set(false);
        if played && time::wait_until(20, || level() == 0) { Ok(()) } else { Err(Fault::Stuck) }
    }

    fn hold(&self, value: i16) -> Result<(), Fault> {
        self.restart(value)?;
        time::wait_ms(8);
        self.finish()
    }

    /// Goes from one value to another along an S in 48 ms, slow enough to stay under
    /// what can be heard. The original has nearly the same curve in a table.
    fn ramp(&self, from: i32, to: i32) -> Result<(), Fault> {
        const LENGTH: i32 = 768;
        self.restart(from as i16)?;
        for i in 0..LENGTH {
            let t = (i << 15) / LENGTH;
            let square = t * t >> 15;
            let smooth = (3 * square) - (2 * (square * t >> 15));
            let sample = from + ((to - from) * (smooth >> 2) >> 13);
            if !time::wait_until(100, || SAMPLES.push(sample as i16)) {
                return Err(Fault::Stuck);
            }
        }
        self.finish()
    }

    fn set_rate(&self, rate: Rate) -> Result<(), Fault> {
        const LOAD: u32 = 0x100;
        let (oversampling, first) = rate.dividers();
        let second = (OVERSAMPLING[oversampling as usize] * first / 1_500).saturating_sub(1);
        start_converter();
        clear(CLOCKS, 0x0100_0000);
        modify(DIVIDER, 0x2FF, second | LOAD);
        if !time::wait_until(5, || read(DIVIDER) & LOAD == 0) {
            return Err(Fault::Stuck);
        }
        modify(CLOCKS, 0x001F_E000, (first - 1) << 13);
        modify(CONVERTER, 0x0001_C000, oversampling << 14);
        set(CLOCKS, 0x0020_0000);
        set(CLOCKS, 0x0100_0000);
        set(HEADPHONE, 0x1000);
        clear(HEADPHONE, 0x1000);
        Ok(())
    }

    /// Finds the clock of the converter from the speed at which it takes samples.
    fn measure_clock(&mut self, value: i16) -> Result<(), Fault> {
        const TIME: u32 = 20;
        CLOCK.set(SLOW_CLOCK);
        self.set_rate(Rate::Ramp)?;
        self.restart(value)?;
        time::wait_ms(2);
        let before = GIVEN.get();
        time::wait_ms(TIME);
        self.speed = GIVEN.get().wrapping_sub(before);
        self.finish()?;
        // One block each millisecond with the slow clock.
        if self.speed > TIME * 3 / 2 {
            CLOCK.set(FAST_CLOCK);
        }
        Ok(())
    }

    fn raise_output(&mut self) -> Result<(), Fault> {
        const LOWEST: i32 = -32_768;
        clear(RECORDER_PATH, 0x40);
        clear(HEADPHONE, 0x19);
        clear(HEADPHONE, 0x0001_0000);
        time::wait_ms(1);
        set(HEADPHONE, path::OUTPUT_STAGE);
        clear(HEADPHONE, 0x1E00_0000);
        time::wait_ms(1);
        clear(HEADPHONE, 0x0002_0000);
        time::wait_ms(1);
        for bit in [0x1000_0000, 0x0800_0000, 0x0400_0000, 0x0200_0000] {
            set(HEADPHONE, bit);
            time::wait_ms(1);
        }
        clear(HEADPHONE, 0xE000_0000);
        time::wait_ms(1);
        clear(HEADPHONE, 0x0004_0000);
        time::wait_ms(1);
        clear(HEADPHONE, path::POWER_DOWN);
        set(HEADPHONE, 0x1000);
        clear(HEADPHONE, 0x1000);
        clear(HEADPHONE, 0x3E0);
        set(HEADPHONE, path::OUTPUT_STAGE);

        self.measure_clock(LOWEST as i16)?;
        self.set_rate(Rate::Ramp)?;
        self.hold(LOWEST as i16)?;
        set(MICROPHONE, path::RAMP);
        let ramp_level = |value: u32| modify(RECORDER_PATH, path::RAMP_LEVEL, value << 17);
        ramp_level(30);
        clear(HEADPHONE, 4);
        clear(HEADPHONE, 2);
        time::wait_ms(5);
        // The table of the original at 0x8DF19C: level, milliseconds.
        const CHARGE: [(u8, u8); 6] = [(16, 5), (15, 30), (16, 8), (30, 10), (16, 1), (30, 0)];
        const SETTLE: [u8; 11] = [16, 15, 14, 7, 12, 6, 3, 8, 4, 2, 1];
        for (value, ms) in CHARGE {
            ramp_level(value.into());
            time::wait_ms(ms.into());
        }
        clear(MICROPHONE, path::RAMP_SWITCH);
        time::wait_ms(1);
        set(MICROPHONE, path::RAMP_SWITCH);
        for value in SETTLE {
            ramp_level(value.into());
            time::wait_ms(1);
        }
        self.ramp(-32_696, -1_716)?;
        set(MICROPHONE, path::RAMP_SWITCH);
        ramp_level(30);
        clear(MICROPHONE, path::RAMP);
        self.hold(0)?;
        time::wait_ms(5);
        clear(HEADPHONE, path::OUTPUT_STAGE);
        clear(PORT, 2);
        set(PORT, 2);
        // The fifth of its six gains, the one the original always plays music with.
        modify(HEADPHONE, 0x01F0_0000, 0x10 << 20);
        Ok(())
    }

    fn lower_output(&self) -> Result<(), Fault> {
        clear(RECORDER_PATH, 0x40);
        let ramped = self
            .set_rate(Rate::Ramp)
            .and_then(|()| self.hold(0))
            .and_then(|()| {
                time::wait_ms(5);
                set(MICROPHONE, path::RAMP);
                time::wait_ms(5);
                self.ramp(0, -32_768)
            });
        // Done even when the ramp failed: everything ends switched off.
        for value in (1..32).step_by(2) {
            modify(HEADPHONE, 0x3E0, value << 5 | 2);
            time::wait_ms(1);
        }
        set(HEADPHONE, 4);
        time::wait_ms(60);
        clear(MICROPHONE, path::RAMP);
        for bits in [path::POWER_DOWN, 0x1000, 0x0003_0000, path::OUTPUT_STAGE, 8, 0x10, 1] {
            set(HEADPHONE, bits);
        }
        ramped
    }
}

fn start_converter() {
    const CLOCK: u32 = 1 << 5;
    const RESET: u32 = 1 << 21;
    clear(GATES, CLOCK);
    set(GATES, RESET);
    clear(GATES, RESET);
    let clocks = read(CLOCKS) & !0x0500_0000 | 0x001F_E000;
    write(CLOCKS, clocks);
    write(CLOCKS, clocks | 0x0120_0000);
    set(CONVERTER, 0x2000);
    modify(START, 0x0200_0000, 0x0100_0000);
    write(PORT_FORMAT, 0x2F);
    write(PORT, 0x13);
}

fn reserve_buffer() {
    crate::cpu::without_fast(|| {
        const APPLY: u32 = 0x800;
        set(BUFFERS, 0x2_0020);
        modify(BUFFER_USERS, 0x3E0, 0x200 + 0x80 * NUMBER);
        let value = read(BUFFERS) & 0xFFFF_087F | NUMBER << 7 | APPLY;
        write(BUFFERS, value);
        write(BUFFERS, value & !APPLY);
        set(BUFFERS_IN_USE, 1 << NUMBER);
    });
}

/// The registers that matter to sound and to the microphone, for the log.
pub fn state() -> [u32; 8] {
    [CLOCKS, GATES, START, HEADPHONE, CONVERTER, RECORDER_PATH, MICROPHONE, SUPPLY].map(read)
}
