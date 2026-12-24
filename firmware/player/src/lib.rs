//! From the packets of a phone to the samples of the converter: waiting line,
//! decoding, exact speed, protection of the speaker, volume.
#![cfg_attr(not(test), no_std)]

mod analyser;
pub mod chime;
mod packets;
mod resampler;
mod shaper;
mod taps;

use bluetooth::avdtp::{Codec, Format, Media};

pub use analyser::Analyser;
use packets::Packets;
use resampler::Resampler;
use shaper::Shaper;

/// What a phone is told of our delay, in tenths of a millisecond: the waiting line and
/// the samples ready for the converter.
pub const DELAY: u16 = 1_700;

/// The waiting line the player aims at, in milliseconds. Long enough for a lost radio
/// packet to be sent again several times.
const TARGET: u32 = 150;
/// The largest block a decoder gives: one AAC frame.
const BLOCK: usize = 1_024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Stopped,
    /// Waits for the line to be long enough.
    Filling,
    Playing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub packets: u32,
    /// Packets that never came, by their numbers.
    pub missing: u32,
    pub damaged: u32,
    /// Times the line ran dry.
    pub gaps: u32,
}

pub struct Player {
    state: State,
    format: Option<Format>,
    packets: Packets,
    sbc: audio::sbc::Decoder,
    block: [i16; BLOCK],
    length: usize,
    position: usize,
    resampler: Resampler,
    shaper: Shaper,
    analyser: Analyser,
    next_sequence: Option<u16>,
    /// The rate of the converter.
    output_rate: u32,
    /// The length of the line over the last seconds, in 256ths of a sample.
    average: u32,
    counters: Counters,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub const fn new() -> Self {
        Self {
            state: State::Stopped,
            format: None,
            packets: Packets::new(),
            sbc: audio::sbc::Decoder::new(),
            block: [0; BLOCK],
            length: 0,
            position: 0,
            resampler: Resampler::new(),
            shaper: Shaper::new(),
            analyser: Analyser::new(),
            next_sequence: None,
            output_rate: 44_100,
            average: 0,
            counters: Counters { packets: 0, missing: 0, damaged: 0, gaps: 0 },
        }
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    /// `output_rate` is the exact rate of the converter for this format.
    pub fn start(&mut self, format: Format, output_rate: u32) {
        self.stop();
        self.format = Some(format);
        self.output_rate = output_rate;
        self.shaper.set_rate(output_rate);
        self.state = State::Filling;
    }

    pub fn stop(&mut self) {
        self.state = State::Stopped;
        self.packets.clear();
        self.sbc.reset();
        self.length = 0;
        self.position = 0;
        self.next_sequence = None;
        self.average = 0;
        self.resampler.reset();
        self.shaper.reset();
        self.analyser.reset();
    }

    pub fn is_stopped(&self) -> bool {
        self.state == State::Stopped
    }

    /// From 0 to 127.
    pub fn set_volume(&mut self, volume: u8) {
        self.shaper.set_volume(volume);
    }

    /// How loud the music is in ten bands, the lowest first, each from 0 to 10.
    pub fn levels(&mut self) -> [u8; 10] {
        self.analyser.levels()
    }

    /// Takes a packet of the phone. When the line is full the packet is lost.
    pub fn receive(&mut self, media: &Media<'_>) {
        let (Some(format), false) = (self.format, self.state == State::Stopped) else { return };
        self.counters.packets += 1;
        if let Some(expected) = self.next_sequence {
            let missing = media.sequence.wrapping_sub(expected);
            if missing < 0x100 {
                self.counters.missing += u32::from(missing);
            }
        }
        self.next_sequence = Some(media.sequence.wrapping_add(1));
        let content = match format.codec {
            Codec::Sbc => read_sbc_header(media.payload),
            _ => None,
        };
        match content {
            Some((samples, frames)) if self.packets.push(frames, samples) => {}
            _ => self.counters.damaged += 1,
        }
    }

    /// Samples waiting, at the rate of the phone.
    fn waiting(&self) -> u32 {
        self.packets.samples() + (self.length - self.position) as u32
    }

    /// Fills `out` with the next samples: music, or silence when there is none.
    /// Returns whether anything can be heard.
    pub fn pull(&mut self, out: &mut [i16]) -> bool {
        out.fill(0);
        let Some(format) = self.format else { return false };
        let target = TARGET * format.sample_rate / 1_000;
        match self.state {
            State::Stopped => return false,
            State::Filling => {
                if self.waiting() < target {
                    return false;
                }
                self.average = self.waiting() << 8;
                self.state = State::Playing;
                self.shaper.fade_in();
            }
            State::Playing => {}
        }

        let step = self.step(format.sample_rate, target, out.len());
        self.resampler.set_step(step);
        let mut done = 0;
        while done < out.len() {
            if self.position == self.length && !self.decode() {
                self.counters.gaps += 1;
                self.state = State::Filling;
                break;
            }
            let (used, made) = self.resampler.run(&self.block[self.position..self.length], &mut out[done..]);
            self.position += used;
            done += made;
        }
        self.analyser.run(&out[..done]);
        self.shaper.run(&mut out[..done]);
        if done < out.len() {
            self.shaper.fade_out(&mut out[done..]);
        }
        true
    }

    /// The clocks of the phone and of the box never agree. The box plays up to 0.2 %
    /// faster or slower, too little to be heard, to keep the line at its length.
    fn step(&mut self, input_rate: u32, target: u32, samples: usize) -> u32 {
        const MOST: i64 = 1 << 32 >> 9;
        // The packets come in bursts: only the length over about four seconds means something.
        let weight = (samples as i64 * 16) / i64::from(self.output_rate / 256);
        let (now, average) = (i64::from(self.waiting()) << 8, i64::from(self.average));
        self.average = (average + ((now - average) * weight >> 14)) as u32;
        let excess = (i64::from(self.average >> 8) - i64::from(target)).clamp(-(1 << 20), 1 << 20);
        // A line too long or too short by half asks for the most.
        let correction = (excess * MOST * 2 / i64::from(target)).clamp(-MOST, MOST);
        let exact = (u64::from(input_rate) << 32) / u64::from(self.output_rate);
        // The resampler counts in 65536ths of a sample; what is lost is far below a clock's error.
        ((exact as i64 + correction) >> 16) as u32
    }

    /// Decodes the next frame of the line into `block`.
    fn decode(&mut self) -> bool {
        self.position = 0;
        self.length = 0;
        while let Some(frames) = self.packets.front() {
            match self.sbc.decode(frames, &mut self.block) {
                Ok(decoded) => {
                    self.length = decoded.samples;
                    self.packets.advance(decoded.consumed, decoded.samples as u32);
                    return true;
                }
                Err(_) => {
                    self.counters.damaged += 1;
                    self.packets.drop_front();
                }
            }
        }
        false
    }
}

/// The samples a packet holds and its frames. Our packets are long enough for a phone
/// never to have to cut a frame.
fn read_sbc_header(payload: &[u8]) -> Option<(u32, &[u8])> {
    const CUT: u8 = 0x80;
    let (header, frames) = payload.split_first()?;
    let count = u32::from(header & 0x0F);
    let shape = *frames.get(1)?;
    let blocks = 4 * (u32::from(shape >> 4 & 3) + 1);
    let bands = 4 * (u32::from(shape & 1) + 1);
    (header & CUT == 0 && count > 0).then_some((count * blocks * bands, frames))
}
