//! From the packets of a phone to the samples of the converter: waiting line,
//! decoding, exact speed, protection of the speaker, volume.
#![cfg_attr(not(test), no_std)]

mod analyser;
pub mod chime;
mod packets;
mod resampler;
mod shaper;
mod sounds;
mod taps;

use audio::{Concealment, Decoded};
use bluetooth::avdtp::{Codec, Format, Media};

pub use analyser::Analyser;
use packets::Packets;
use resampler::Resampler;
pub use shaper::Filter;
use shaper::Shaper;

/// What a phone is told of our delay, in tenths of a millisecond: the waiting line and
/// the samples ready for the converter.
pub const DELAY: u16 = 1_700;

/// The waiting line the player aims at, in milliseconds. Long enough for a lost radio
/// packet to be sent again several times.
const TARGET: u32 = 150;
pub const VOICE_RATE: u32 = 8_000;
/// The largest block a decoder gives.
const BLOCK: usize = audio::aac::FRAME;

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
    /// It stopped in the middle of the sound.
    is_cut: bool,
    format: Option<Format>,
    /// Sound that comes as samples, not as packets of a phone: the line aimed at, in
    /// milliseconds. `format` only gives its rate.
    raw: Option<u32>,
    packets: Packets,
    sbc: audio::sbc::Decoder,
    aac: audio::aac::Decoder,
    concealment: Concealment,
    block: [i16; BLOCK],
    length: usize,
    position: usize,
    resampler: Resampler,
    shaper: Shaper,
    analyser: Analyser,
    next_sequence: Option<u16>,
    /// The time of a frame that goes on in the next packet.
    unfinished: Option<u32>,
    /// Samples in the last packet: a lost one had as many.
    packet_samples: u32,
    /// The rate of the converter.
    output_rate: u32,
    /// The length to keep the line at, in samples.
    target: u32,
    /// Its length over the last seconds, in 256ths of a sample.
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
            is_cut: false,
            format: None,
            raw: None,
            packets: Packets::new(),
            sbc: audio::sbc::Decoder::new(),
            aac: audio::aac::Decoder::new(),
            concealment: Concealment::new(),
            block: [0; BLOCK],
            length: 0,
            position: 0,
            resampler: Resampler::new(),
            shaper: Shaper::new(),
            analyser: Analyser::new(),
            next_sequence: None,
            unfinished: None,
            packet_samples: 0,
            output_rate: 44_100,
            target: 0,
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
        self.is_cut |= self.state == State::Playing;
        self.state = State::Stopped;
        self.raw = None;
        self.packets.clear();
        self.sbc.reset();
        self.aac.reset();
        self.concealment = Concealment::new();
        self.length = 0;
        self.position = 0;
        self.next_sequence = None;
        self.unfinished = None;
        self.packet_samples = 0;
        self.average = 0;
        self.resampler.reset();
        self.shaper.reset();
        self.analyser.reset();
    }

    /// Plays samples that `receive_raw` brings: a call or the 3.5 mm input. They come at a steady
    /// pace, and nobody wants to wait for them: a line of `target` milliseconds is enough.
    pub fn start_raw(&mut self, sample_rate: u32, target: u32, output_rate: u32) {
        self.start(Format { codec: Codec::Sbc, sample_rate, channels: 1 }, output_rate);
        self.raw = Some(target);
    }

    /// Samples of 16 bits, the low byte first.
    pub fn receive_raw(&mut self, bytes: &[u8]) {
        if self.raw.is_some() {
            self.packets.push(bytes, bytes.len() as u32 / 2);
        }
    }

    /// Whether the sound was cut since the last call: what comes next does not follow it.
    pub fn was_cut(&mut self) -> bool {
        core::mem::take(&mut self.is_cut)
    }

    pub fn is_stopped(&self) -> bool {
        self.state == State::Stopped
    }

    /// From 0 to 127.
    pub fn set_volume(&mut self, volume: u8) {
        self.shaper.set_volume(volume);
    }

    /// Changes the third sound while it plays.
    pub fn tune(&mut self, place: u8, values: Filter) {
        self.shaper.tune(place, values);
    }

    /// 0 is the normal sound, 1 the bass boost, 2 the one that can be tuned.
    pub fn set_sound(&mut self, sound: u8) {
        self.shaper.set_sound(sound);
    }

    /// How loud each octave has been since the last call, for the screen: see `Analyser`.
    pub fn loudness(&mut self) -> [Option<u16>; 10] {
        self.analyser.loudness()
    }

    /// Takes a packet of the phone. When the line is full the packet is lost.
    pub fn receive(&mut self, media: &Media<'_>) {
        let (Some(format), false) = (self.format, self.state == State::Stopped) else { return };
        self.counters.packets += 1;
        let missing = self.next_sequence.map_or(0, |expected| media.sequence.wrapping_sub(expected));
        self.next_sequence = Some(media.sequence.wrapping_add(1));
        // More than that is not a loss, but a phone that started its numbers again.
        if missing < 0x100 {
            self.counters.missing += u32::from(missing);
            self.keep_places(missing, format.sample_rate);
        }

        let goes_on = missing == 0 && self.unfinished == Some(media.timestamp);
        self.unfinished = (format.codec == Codec::Aac && !media.is_last).then_some(media.timestamp);
        let is_kept = if goes_on {
            self.packets.extend(media.payload)
        } else {
            let content = match format.codec {
                Codec::Sbc => read_sbc_header(media.payload),
                Codec::Aac => (!media.payload.is_empty()).then_some((BLOCK as u32, media.payload)),
            };
            content.is_some_and(|(samples, frames)| {
                self.packet_samples = samples;
                self.packets.push(frames, samples)
            })
        };
        if !is_kept {
            self.counters.damaged += 1;
        }
    }

    /// Packets have been lost while the music plays: time goes on without them.
    fn keep_places(&mut self, lost: u16, sample_rate: u32) {
        for _ in 0..lost {
            if self.state != State::Playing || self.waiting() > 2 * TARGET * sample_rate / 1_000 {
                return;
            }
            self.packets.push(&[], self.packet_samples);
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
        match self.state {
            State::Stopped => return false,
            State::Filling => {
                let target = self.raw.unwrap_or(TARGET) * format.sample_rate / 1_000;
                // The finest settings of SBC fill the memory first: a shorter line, then.
                if self.waiting() < target && !self.packets.is_filling_up() {
                    return false;
                }
                self.target = target.min(self.waiting());
                self.average = self.waiting() << 8;
                self.state = State::Playing;
                self.shaper.fade_in();
            }
            State::Playing => {}
        }

        let step = self.step(format.sample_rate, out.len());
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
    fn step(&mut self, input_rate: u32, samples: usize) -> u32 {
        const MOST: i64 = 1 << 32 >> 9;
        // The packets come in bursts: only the length over about four seconds means something.
        let weight = i64::from(samples as u32 * 16 / (self.output_rate / 256));
        let (now, average) = (i64::from(self.waiting()) << 8, i64::from(self.average));
        self.average = (average + (((now - average) * weight) >> 14)) as u32;
        let excess = (i64::from(self.average >> 8) - i64::from(self.target)).clamp(-(1 << 20), 1 << 20);
        // A line too long or too short by half asks for the most.
        let correction = (audio::divide((excess * MOST * 2).unsigned_abs(), self.target) as i64 * excess.signum()).clamp(-MOST, MOST);
        let exact = audio::divide(u64::from(input_rate) << 32, self.output_rate);
        // The resampler counts in 65536ths of a sample; what is lost is far below a clock's error.
        ((exact as i64 + correction) >> 16) as u32
    }

    /// Decodes the next frame of the line into `block`.
    fn decode(&mut self) -> bool {
        self.position = 0;
        self.length = 0;
        let (Some(format), Some((bytes, samples))) = (self.format, self.packets.front()) else { return false };
        let decoded = match format.codec {
            _ if bytes.is_empty() => None,
            _ if self.raw.is_some() => {
                for (sample, bytes) in self.block.iter_mut().zip(bytes.chunks_exact(2)) {
                    *sample = i16::from_le_bytes([bytes[0], bytes[1]]);
                }
                Some(Decoded { consumed: bytes.len(), samples: bytes.len() / 2, sample_rate: format.sample_rate })
            }
            Codec::Sbc => self.sbc.decode(bytes, &mut self.block).ok(),
            Codec::Aac => self.aac.decode(bytes, &mut self.block).ok(),
        };
        if let Some(decoded) = decoded {
            self.length = decoded.samples;
            self.packets.advance(decoded.consumed, decoded.samples as u32);
            self.concealment.received(&mut self.block[..self.length]);
        } else {
            if !bytes.is_empty() {
                self.counters.damaged += 1;
                self.packets.empty_front();
            }
            self.length = samples.min(BLOCK);
            self.packets.advance(0, self.length as u32);
            self.concealment.lost(&mut self.block[..self.length]);
        }
        true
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
