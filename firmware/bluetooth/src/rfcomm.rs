//! The serial ports (RFCOMM 1.2, credit-based flow control).

#[cfg(feature = "calls")]
use crate::calls::{Call, Calls, Request};
use crate::wire::{Packet, Reader};
use crate::{Event, host::Send};

/// The number of our serial port, published over SDP.
pub const PORT: u8 = 1;
#[cfg(not(feature = "calls"))]
const PORTS: [u8; 1] = [PORT];
#[cfg(feature = "calls")]
const PORTS: [u8; 2] = [PORT, crate::calls::PORT];

const FRAME: usize = 256;
const CREDITS: u8 = 7;

mod control {
    pub const SABM: u8 = 0x2F;
    pub const UA: u8 = 0x63;
    pub const DM: u8 = 0x0F;
    pub const DISC: u8 = 0x43;
    pub const UIH: u8 = 0xEF;
    pub const POLL: u8 = 0x10;
}

mod message {
    pub const NOT_SUPPORTED: u8 = 0x04;
    pub const TEST: u8 = 0x08;
    pub const FLOW_OFF: u8 = 0x18;
    pub const FLOW_ON: u8 = 0x28;
    pub const LINE_STATUS: u8 = 0x14;
    pub const PARAMETERS: u8 = 0x20;
    pub const PORT: u8 = 0x24;
    pub const MODEM: u8 = 0x38;
}

pub struct Serial {
    ports: [Port; PORTS.len()],
    #[cfg(feature = "calls")]
    calls: Calls,
}

struct Port {
    is_open: bool,
    frame: u16,
    /// Frames the other side still allows us.
    credits: u16,
    /// Frames we still allow the other side.
    granted: u8,
}

impl Default for Serial {
    fn default() -> Self {
        Self::new()
    }
}

impl Port {
    const fn new() -> Self {
        Self { is_open: false, frame: 127, credits: 0, granted: 0 }
    }

    fn send(&mut self, port: u8, bytes: &[u8], output: &mut dyn Send) -> bool {
        let frames = bytes.len().div_ceil(self.frame.into());
        if !self.is_open || frames > self.credits.into() {
            return false;
        }
        for chunk in bytes.chunks(self.frame.into()) {
            if !send_frame(port, control::UIH, false, None, &[chunk], output) {
                return false;
            }
            self.credits -= 1;
        }
        true
    }
}

impl Serial {
    pub const fn new() -> Self {
        Self {
            ports: [const { Port::new() }; PORTS.len()],
            #[cfg(feature = "calls")]
            calls: Calls::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.ports[0].is_open
    }

    /// The whole session.
    pub fn closed(&mut self, notify: &mut dyn FnMut(Event<'_>)) {
        for i in 0..PORTS.len() {
            self.port_closed(i, notify);
        }
    }

    fn port_closed(&mut self, i: usize, notify: &mut dyn FnMut(Event<'_>)) {
        if !core::mem::replace(&mut self.ports[i], Port::new()).is_open {
            return;
        }
        if i == 0 {
            notify(Event::SerialClosed);
        }
        #[cfg(feature = "calls")]
        if i == 1 {
            self.calls = Calls::new();
            notify(Event::Call(Call::None));
        }
    }

    /// Sends all of `bytes`, or nothing if the other side has no room.
    pub fn send(&mut self, bytes: &[u8], output: &mut dyn Send) -> bool {
        self.ports[0].send(PORT << 1, bytes, output)
    }

    /// The phone can give its calls to the box.
    #[cfg(feature = "calls")]
    pub fn has_calls(&self) -> bool {
        self.ports[1].is_open
    }

    #[cfg(feature = "calls")]
    pub fn ask(&mut self, request: Request, output: &mut dyn Send) -> bool {
        self.calls.ask(request);
        self.talk(output);
        self.has_calls()
    }

    /// Sends the next command, if the phone answered the last one and has room.
    #[cfg(feature = "calls")]
    fn talk(&mut self, output: &mut dyn Send) {
        if let Some(line) = self.calls.to_send()
            && self.ports[1].send(PORTS[1] << 1, line, output)
        {
            self.calls.sent();
        }
    }

    pub fn receive(&mut self, packet: &[u8], output: &mut dyn Send, notify: &mut dyn FnMut(Event<'_>)) {
        let Some(frame) = Frame::read(packet) else { return };
        let Frame { port, control, poll, mut body } = frame;
        let place = PORTS.iter().position(|own| own << 1 == port);
        match control {
            control::SABM if port == 0 || place.is_some() => {
                send_frame(port, control::UA | control::POLL, true, None, &[], output);
                if let Some(i) = place
                    && !core::mem::replace(&mut self.ports[i].is_open, true)
                {
                    const READY: u8 = 0x8D;
                    send_message(message::MODEM, true, &[port << 2 | 0b11, READY], output);
                    if i == 0 {
                        notify(Event::SerialOpened);
                    }
                    #[cfg(feature = "calls")]
                    if i == 1 {
                        self.talk(output);
                    }
                }
            }
            control::SABM => {
                send_frame(port, control::DM | control::POLL, true, None, &[], output);
            }
            control::DISC => {
                send_frame(port, control::UA | control::POLL, true, None, &[], output);
                match place {
                    Some(i) => self.port_closed(i, notify),
                    None => self.closed(notify),
                }
            }
            control::DM => self.closed(notify),
            control::UIH if port == 0 => self.manage(body, output),
            control::UIH => {
                let Some(i) = place.filter(|i| self.ports[*i].is_open) else { return };
                let own = &mut self.ports[i];
                if poll {
                    own.credits += u16::from(body.u8().unwrap_or(0));
                }
                if !body.is_empty() {
                    own.granted = own.granted.saturating_sub(1);
                    if i == 0 {
                        notify(Event::Serial(body.0));
                    }
                    #[cfg(feature = "calls")]
                    if i == 1 {
                        self.calls.receive(body.0, notify);
                    }
                }
                #[cfg(feature = "calls")]
                self.talk(output);
                let own = &mut self.ports[i];
                if own.granted <= CREDITS / 2 {
                    let more = CREDITS - own.granted;
                    if send_frame(port, control::UIH | control::POLL, false, Some(more), &[], output) {
                        own.granted = CREDITS;
                    }
                }
            }
            _ => {}
        }
    }

    /// The control channel of the session.
    fn manage(&mut self, mut reader: Reader<'_>, output: &mut dyn Send) {
        let (Some(kind), Some(length)) = (reader.u8(), read_length(&mut reader)) else { return };
        let (is_command, kind) = (kind & 0b10 != 0, kind >> 2);
        let Some(body) = reader.take(length) else { return };
        if !is_command {
            return;
        }
        match (kind, body) {
            (message::PARAMETERS, &[port, flow, priority, timer, low, high, retries, credits]) => {
                const CREDITS_WANTED: u8 = 0xF0;
                const CREDITS_AGREED: u8 = 0xE0;
                let Some(i) = PORTS.iter().position(|own| own << 1 == port) else {
                    // Refused when it is opened.
                    return send_message(kind, false, body, output);
                };
                let own = &mut self.ports[i];
                own.frame = u16::from_le_bytes([low, high]).clamp(1, FRAME as u16);
                let with_credits = flow & 0xF0 == CREDITS_WANTED;
                // Without credits the other side relies on L2CAP alone.
                own.credits = if with_credits { u16::from(credits & 7) } else { u16::MAX };
                own.granted = if with_credits { CREDITS } else { u8::MAX };
                let [low, high] = own.frame.to_le_bytes();
                let flow = if with_credits { CREDITS_AGREED } else { 0 };
                let answer = [port, flow, priority, timer, low, high, retries, CREDITS];
                send_message(kind, false, &answer, output);
            }
            (message::PORT, &[port]) => {
                const SPEED_9600_8N1: [u8; 7] = [0x03, 0x03, 0x00, 0x11, 0x13, 0x7F, 0x3F];
                let [a, b, c, d, e, f, g] = SPEED_9600_8N1;
                send_message(kind, false, &[port, a, b, c, d, e, f, g], output);
            }
            (
                message::MODEM
                | message::PORT
                | message::LINE_STATUS
                | message::TEST
                | message::FLOW_ON
                | message::FLOW_OFF,
                body,
            ) => send_message(kind, false, body, output),
            _ => send_message(message::NOT_SUPPORTED, false, &[kind << 2 | 0b11], output),
        }
    }
}

struct Frame<'a> {
    port: u8,
    control: u8,
    poll: bool,
    body: Reader<'a>,
}

impl<'a> Frame<'a> {
    fn read(packet: &'a [u8]) -> Option<Self> {
        let (check, frame) = packet.split_last()?;
        let mut body = Reader(frame);
        let (address, control) = (body.u8()?, body.u8()?);
        let length = read_length(&mut body)?;
        let poll = control & control::POLL != 0;
        let control = control & !control::POLL;
        let covered = if control == control::UIH { &frame[..2] } else { &frame[..frame.len() - body.0.len()] };
        let has_credits = poll && control == control::UIH && address >> 2 != 0;
        let valid = checksum(covered) == *check && body.0.len() == length + usize::from(has_credits);
        valid.then_some(Self { port: address >> 2, control, poll, body })
    }
}

fn read_length(reader: &mut Reader<'_>) -> Option<usize> {
    let low = reader.u8()?;
    let high = if low & 1 == 0 { reader.u8()? } else { 0 };
    Some(usize::from(low >> 1) | usize::from(high) << 7)
}

/// `answers` tells an answer to a frame of the other side, which opened the session,
/// from a frame of our own.
fn send_frame(port: u8, control: u8, answers: bool, credits: Option<u8>, body: &[&[u8]], output: &mut dyn Send) -> bool {
    let length: usize = body.iter().map(|part| part.len()).sum();
    let mut header = Packet::<6>::new();
    header.u8(port << 2 | u8::from(answers) << 1 | 1).u8(control);
    if length < 128 {
        header.u8((length as u8) << 1 | 1);
    } else {
        header.le16((length as u16) << 1);
    }
    let covered = if control & !control::POLL == control::UIH { 2 } else { header.len() };
    let Some(check) = header.finish().map(|header| checksum(&header[..covered])) else { return false };
    if let Some(credits) = credits {
        header.u8(credits);
    }
    match (header.finish(), body) {
        (Some(header), []) => output.send(&[header, &[check]]),
        (Some(header), [body]) => output.send(&[header, body, &[check]]),
        (Some(header), [start, body]) => output.send(&[header, start, body, &[check]]),
        _ => false,
    }
}

fn send_message(kind: u8, is_command: bool, body: &[u8], output: &mut dyn Send) {
    let header = [kind << 2 | u8::from(is_command) << 1 | 1, (body.len() as u8) << 1 | 1];
    if body.len() < 128 {
        send_frame(0, control::UIH, false, None, &[&header, body], output);
    }
}

/// CRC-8 of TS 07.10.
fn checksum(bytes: &[u8]) -> u8 {
    let crc = bytes.iter().fold(0xFF, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| if crc & 1 != 0 { crc >> 1 ^ 0xE0 } else { crc >> 1 })
    });
    0xFF - crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_matches_the_frames_seen_in_the_field() {
        // Opening the control channel, and its answer: 03 3F 01 1C and 03 73 01 D7.
        assert_eq!(checksum(&[0x03, 0x3F, 0x01]), 0x1C);
        assert_eq!(checksum(&[0x03, 0x73, 0x01]), 0xD7);
    }
}
