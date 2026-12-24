//! Receives music (AVDTP 1.3 and A2DP 1.3, sink side). The phone leads: it reads
//! what the box can play, picks a format, then opens and starts the stream.

use crate::wire::{Packet, Reader};
use crate::{Event, host::Send};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Sbc,
    Aac,
    AptX,
    AptXHd,
    Ldac,
}

/// A format the box offers. `information` is what A2DP calls the codec specific
/// information elements, every supported choice set.
#[derive(Clone, Copy, Debug)]
pub struct Endpoint {
    pub codec: Codec,
    pub information: &'static [u8],
}

/// Every choice of the standard; the source picks one of each. Phones stop at a
/// bitpool of 53; more lets a computer use the finer settings known as SBC XQ.
pub const SBC: Endpoint = Endpoint { codec: Codec::Sbc, information: &[0xFF, 0xFF, 2, 94] };

/// AAC-LC, 44.1 and 48 kHz, mono or stereo, variable rate, 320 kbit/s at most.
pub const AAC: Endpoint = Endpoint { codec: Codec::Aac, information: &[0xC0, 0x01, 0x8C, 0x84, 0xE2, 0x00] };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub codec: Codec,
    pub sample_rate: u32,
    pub channels: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Media<'a> {
    pub sequence: u16,
    pub timestamp: u32,
    /// Starts with the header of the codec, if it has one.
    pub payload: &'a [u8],
}

const AUDIO: u8 = 0;
const SINK: u8 = 1;

mod category {
    pub const MEDIA_TRANSPORT: u8 = 1;
    pub const MEDIA_CODEC: u8 = 7;
    pub const DELAY_REPORTING: u8 = 8;
}

mod signal {
    pub const DISCOVER: u8 = 1;
    pub const GET_CAPABILITIES: u8 = 2;
    pub const SET_CONFIGURATION: u8 = 3;
    pub const GET_CONFIGURATION: u8 = 4;
    pub const RECONFIGURE: u8 = 5;
    pub const OPEN: u8 = 6;
    pub const START: u8 = 7;
    pub const CLOSE: u8 = 8;
    pub const SUSPEND: u8 = 9;
    pub const ABORT: u8 = 10;
    pub const GET_ALL_CAPABILITIES: u8 = 12;
    pub const DELAY_REPORT: u8 = 13;
}

mod refusal {
    pub const BAD_LENGTH: u8 = 0x11;
    pub const BAD_ENDPOINT: u8 = 0x12;
    pub const IN_USE: u8 = 0x13;
    pub const UNSUPPORTED: u8 = 0x29;
    pub const BAD_STATE: u8 = 0x31;
}

const COMMAND: u8 = 0;
const GENERAL_REJECT: u8 = 1;
const ACCEPT: u8 = 2;
const REJECT: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Configured,
    Open,
    Streaming,
}

type Reply = Packet<96>;

/// The one stream of a link.
pub struct Sink {
    state: State,
    /// Position of the chosen format among the endpoints.
    endpoint: usize,
    information: [u8; 12],
    information_length: usize,
    label: u8,
}

impl Sink {
    pub const fn new() -> Self {
        Self { state: State::Idle, endpoint: 0, information: [0; 12], information_length: 0, label: 0 }
    }

    /// The second channel of a link carries the music.
    pub fn accepts_transport(&self) -> bool {
        self.state == State::Open
    }

    pub fn is_streaming(&self) -> bool {
        self.state == State::Streaming
    }

    pub fn closed(&mut self, notify: &mut dyn FnMut(Event<'_>)) {
        if self.state != State::Idle {
            self.state = State::Idle;
            notify(Event::StreamClosed);
        }
    }

    /// `delay` is the time from reception to sound, in tenths of a millisecond:
    /// video players delay their picture by as much.
    pub fn receive(
        &mut self,
        packet: &[u8],
        endpoints: &[Endpoint],
        delay: u16,
        output: &mut dyn Send,
        notify: &mut dyn FnMut(Event<'_>),
    ) {
        let mut reader = Reader(packet);
        let (Some(header), Some(signal)) = (reader.u8(), reader.u8()) else { return };
        // Answers to our delay reports need nothing, and no valid command to a sink is fragmented.
        if header & 0b1111 != COMMAND {
            return;
        }
        let signal = signal & 0x3F;
        let label = header & 0xF0;
        let mut reply = Reply::new();
        reply.u8(label | ACCEPT).u8(signal);
        let mut report_delay = None;

        match self.answer(signal, reader, endpoints, &mut reply, &mut report_delay, notify) {
            Ok(()) => {}
            Err(Refusal::Unknown) => {
                reply = Reply::new();
                reply.u8(label | GENERAL_REJECT).u8(signal);
            }
            Err(Refusal::Because { error, detail }) => {
                reply = Reply::new();
                reply.u8(label | REJECT).u8(signal);
                if let Some(detail) = detail {
                    reply.u8(detail);
                }
                reply.u8(error);
            }
        }
        if let Some(reply) = reply.finish() {
            output.send(&[reply]);
        }
        if let Some(source) = report_delay {
            self.label = (self.label + 1) & 0xF;
            let [high, low] = delay.to_be_bytes();
            output.send(&[&[self.label << 4 | COMMAND, signal::DELAY_REPORT, source, high, low]]);
        }
    }

    fn answer(
        &mut self,
        signal: u8,
        mut reader: Reader<'_>,
        endpoints: &[Endpoint],
        reply: &mut Reply,
        report_delay: &mut Option<u8>,
        notify: &mut dyn FnMut(Event<'_>),
    ) -> Result<(), Refusal> {
        if signal == signal::DISCOVER {
            for i in 0..endpoints.len() {
                let in_use = self.state != State::Idle && self.endpoint == i;
                reply.u8((i as u8 + 1) << 2 | u8::from(in_use) << 1).u8(AUDIO << 4 | SINK << 3);
            }
            return Ok(());
        }

        let first = reader.u8().ok_or(because(refusal::BAD_LENGTH))? >> 2;
        let endpoint = usize::from(first).wrapping_sub(1);
        let detail = match signal {
            signal::SET_CONFIGURATION | signal::RECONFIGURE => Some(0),
            signal::START | signal::SUSPEND => Some(first << 2),
            _ => None,
        };
        let refuse = |error| Refusal::Because { error, detail };
        let format = endpoints.get(endpoint).ok_or(refuse(refusal::BAD_ENDPOINT))?;
        let current = self.state != State::Idle && self.endpoint == endpoint;
        let needs = |condition: bool| if condition && current { Ok(()) } else { Err(refuse(refusal::BAD_STATE)) };

        match signal {
            signal::GET_CAPABILITIES | signal::GET_ALL_CAPABILITIES => {
                reply.u8(category::MEDIA_TRANSPORT).u8(0);
                write_codec(reply, format.codec, format.information);
                if signal == signal::GET_ALL_CAPABILITIES {
                    reply.u8(category::DELAY_REPORTING).u8(0);
                }
            }
            signal::SET_CONFIGURATION => {
                if self.state != State::Idle {
                    return Err(refuse(refusal::IN_USE));
                }
                let source = reader.u8().ok_or(refuse(refusal::BAD_LENGTH))? & 0xFC;
                let wanted = Configuration::read(reader).ok_or(refuse(refusal::BAD_LENGTH))?;
                let chosen = self.configure(format, &wanted).ok_or(refuse(refusal::UNSUPPORTED))?;
                self.endpoint = endpoint;
                self.state = State::Configured;
                *report_delay = wanted.delay_reporting.then_some(source);
                notify(Event::StreamConfigured(chosen));
            }
            signal::GET_CONFIGURATION => {
                needs(true)?;
                reply.u8(category::MEDIA_TRANSPORT).u8(0);
                write_codec(reply, format.codec, &self.information[..self.information_length]);
            }
            signal::RECONFIGURE => {
                needs(self.state == State::Open)?;
                let wanted = Configuration::read(reader).ok_or(refuse(refusal::BAD_LENGTH))?;
                let chosen = self.configure(format, &wanted).ok_or(refuse(refusal::UNSUPPORTED))?;
                notify(Event::StreamConfigured(chosen));
            }
            signal::OPEN => {
                needs(self.state == State::Configured)?;
                self.state = State::Open;
            }
            signal::START => {
                needs(self.state == State::Open)?;
                self.state = State::Streaming;
                notify(Event::StreamStarted);
            }
            signal::SUSPEND => {
                needs(self.state == State::Streaming)?;
                self.state = State::Open;
                notify(Event::StreamSuspended);
            }
            signal::CLOSE => {
                needs(self.state != State::Configured)?;
                self.closed(notify);
            }
            signal::ABORT => {
                if current {
                    self.closed(notify);
                }
            }
            _ => return Err(Refusal::Unknown),
        }
        Ok(())
    }

    fn configure(&mut self, endpoint: &Endpoint, wanted: &Configuration<'_>) -> Option<Format> {
        let (own_kind, _) = kind(endpoint.codec);
        let chosen = wanted.codec.strip_prefix(&[AUDIO << 4][..])?.strip_prefix(own_kind)?;
        let format = read_format(endpoint, chosen)?;
        self.information.get_mut(..chosen.len())?.copy_from_slice(chosen);
        self.information_length = chosen.len();
        Some(format)
    }
}

enum Refusal {
    Unknown,
    Because { error: u8, detail: Option<u8> },
}

fn because(error: u8) -> Refusal {
    Refusal::Because { error, detail: None }
}

struct Configuration<'a> {
    codec: &'a [u8],
    delay_reporting: bool,
}

impl<'a> Configuration<'a> {
    fn read(mut reader: Reader<'a>) -> Option<Self> {
        let mut configuration = Self { codec: &[], delay_reporting: false };
        while !reader.is_empty() {
            let category = reader.u8()?;
            let length = reader.u8()?;
            let body = reader.take(length.into())?;
            match category {
                category::MEDIA_CODEC => configuration.codec = body,
                category::DELAY_REPORTING => configuration.delay_reporting = true,
                _ => {}
            }
        }
        Some(configuration)
    }
}

/// The codec type of A2DP, with vendor and codec identifiers for those outside of
/// the standard, and the length of what follows.
fn kind(codec: Codec) -> (&'static [u8], usize) {
    match codec {
        Codec::Sbc => (&[0x00], 4),
        Codec::Aac => (&[0x02], 6),
        Codec::AptX => (&[0xFF, 0x4F, 0, 0, 0, 0x01, 0], 1),
        Codec::AptXHd => (&[0xFF, 0xD7, 0, 0, 0, 0x24, 0], 5),
        Codec::Ldac => (&[0xFF, 0x2D, 0x01, 0, 0, 0xAA, 0], 2),
    }
}

fn write_codec(reply: &mut Reply, codec: Codec, information: &[u8]) {
    let (kind, _) = kind(codec);
    reply.u8(category::MEDIA_CODEC).u8((1 + kind.len() + information.len()) as u8);
    reply.u8(AUDIO << 4).bytes(kind).bytes(information);
}

/// The value of the only bit set in `chosen`, if the box offers it. `values` starts
/// with the highest bit.
fn choice<T: Copy>(chosen: u32, offered: u32, values: &[T]) -> Option<T> {
    if chosen.count_ones() != 1 || chosen & offered == 0 {
        return None;
    }
    values.get(values.len().checked_sub(1 + chosen.trailing_zeros() as usize)?).copied()
}

fn read_format(endpoint: &Endpoint, chosen: &[u8]) -> Option<Format> {
    let offered = endpoint.information;
    let (_, length) = kind(endpoint.codec);
    if chosen.len() != length || offered.len() != length {
        return None;
    }
    let part = |bytes: &[u8], at: usize, shift: u32, mask: u32| (u32::from(bytes[at]) >> shift) & mask;
    let (sample_rate, channels) = match endpoint.codec {
        Codec::Sbc => {
            choice(part(chosen, 1, 4, 0xF), part(offered, 1, 4, 0xF), &[4, 8, 12, 16])?;
            choice(part(chosen, 1, 2, 3), part(offered, 1, 2, 3), &[4, 8])?;
            choice(part(chosen, 1, 0, 3), part(offered, 1, 0, 3), &["snr", "loudness"])?;
            if chosen[2] < 2 || chosen[2] > chosen[3] || chosen[3] > offered[3] {
                return None;
            }
            (
                choice(part(chosen, 0, 4, 0xF), part(offered, 0, 4, 0xF), &[16_000, 32_000, 44_100, 48_000])?,
                choice(part(chosen, 0, 0, 0xF), part(offered, 0, 0, 0xF), &[1, 2, 2, 2])?,
            )
        }
        Codec::Aac => {
            choice(chosen[0].into(), offered[0].into(), &["mpeg2-lc", "mpeg4-lc", "", "", "", "", "", ""])?;
            // Twelve rates from 8 to 96 kHz, across two bytes.
            const RATES: [u32; 12] =
                [8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 64_000, 88_200, 96_000];
            let rates = |bytes: &[u8]| u32::from(bytes[1]) << 4 | u32::from(bytes[2]) >> 4;
            (
                choice(rates(chosen), rates(offered), &RATES)?,
                choice(part(chosen, 2, 2, 3), part(offered, 2, 2, 3), &[1, 2])?,
            )
        }
        Codec::AptX | Codec::AptXHd => (
            choice(part(chosen, 0, 4, 0xF), part(offered, 0, 4, 0xF), &[16_000, 32_000, 44_100, 48_000])?,
            choice(part(chosen, 0, 0, 0xF), part(offered, 0, 0, 0xF), &[2, 2, 2, 1])?,
        ),
        Codec::Ldac => (
            choice(part(chosen, 0, 0, 0x3F), part(offered, 0, 0, 0x3F), &[44_100, 48_000, 88_200, 96_000, 176_400, 192_000])?,
            choice(part(chosen, 1, 0, 7), part(offered, 1, 0, 7), &[1, 2, 2])?,
        ),
    };
    Some(Format { codec: endpoint.codec, sample_rate, channels })
}

/// Opens a packet of music (RTP, RFC 3550).
pub fn media(packet: &[u8]) -> Option<Media<'_>> {
    let mut reader = Reader(packet);
    let flags = reader.u8()?;
    if flags >> 6 != 2 {
        return None;
    }
    reader.u8()?;
    let sequence = reader.be16()?;
    let timestamp = reader.be32()?;
    reader.take(4 + 4 * usize::from(flags & 0xF))?;
    if flags & 0x10 != 0 {
        reader.be16()?;
        let words = reader.be16()?;
        reader.take(4 * usize::from(words))?;
    }
    let mut payload = reader.0;
    if flags & 0x20 != 0 {
        let padding = usize::from(*payload.last()?);
        payload = payload.get(..payload.len().checked_sub(padding)?)?;
    }
    Some(Media { sequence, timestamp, payload })
}
