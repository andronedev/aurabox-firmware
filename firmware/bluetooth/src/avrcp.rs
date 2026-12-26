//! Volume, playback buttons and track names (AVRCP 1.5 over AVCTP). The box answers
//! the volume of the phone and sends it the play, next and previous buttons.

use crate::wire::{Packet, Reader};
use crate::{Event, host::Send};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Play = 0x44,
    Stop = 0x45,
    Pause = 0x46,
    Next = 0x4B,
    Previous = 0x4C,
}

const REMOTE_CONTROL: [u8; 2] = [0x11, 0x0E];
const BLUETOOTH_SIG: [u8; 3] = [0x00, 0x19, 0x58];
const PANEL: u8 = 0x48;

mod kind {
    pub const CONTROL: u8 = 0;
    pub const STATUS: u8 = 1;
    pub const NOTIFY: u8 = 3;
    pub const NOT_IMPLEMENTED: u8 = 8;
    pub const ACCEPTED: u8 = 9;
    pub const REJECTED: u8 = 10;
    pub const STABLE: u8 = 12;
    pub const CHANGED: u8 = 13;
    pub const INTERIM: u8 = 15;
}

mod operation {
    pub const VENDOR: u8 = 0x00;
    pub const UNIT_INFO: u8 = 0x30;
    pub const SUBUNIT_INFO: u8 = 0x31;
    pub const PASS_THROUGH: u8 = 0x7C;
}

mod pdu {
    pub const CAPABILITIES: u8 = 0x10;
    pub const ATTRIBUTES: u8 = 0x20;
    pub const PLAY_STATUS: u8 = 0x30;
    pub const REGISTER: u8 = 0x31;
    pub const ABORT_CONTINUING: u8 = 0x41;
    pub const SET_VOLUME: u8 = 0x50;
}

mod notification {
    pub const STATUS: u8 = 1;
    pub const TRACK: u8 = 2;
    pub const VOLUME: u8 = 13;
}

/// What is asked about a track.
mod attribute {
    pub const TITLE: u8 = 1;
    pub const ARTIST: u8 = 2;
}

const INVALID_COMMAND: u8 = 0;
const INVALID_PARAMETER: u8 = 1;

pub struct Remote {
    label: u8,
    /// The label of the phone's request to be told of volume changes.
    volume_label: Option<u8>,
    volume: u8,
}

impl Default for Remote {
    fn default() -> Self {
        Self::new()
    }
}

impl Remote {
    pub const fn new() -> Self {
        Self { label: 0, volume_label: None, volume: 0 }
    }

    pub fn closed(&mut self) {
        self.volume_label = None;
    }

    /// Asks what the phone can tell, once the channel is open.
    pub fn opened(&mut self, output: &mut dyn Send) {
        const EVENTS_SUPPORTED: u8 = 3;
        self.request(kind::STATUS, pdu::CAPABILITIES, &[EVENTS_SUPPORTED], output);
    }

    pub fn press(&mut self, button: Button, output: &mut dyn Send) {
        const RELEASED: u8 = 0x80;
        for state in [0, RELEASED] {
            let label = self.next_label();
            output.send(&[
                &[label << 4],
                &REMOTE_CONTROL,
                &[kind::CONTROL, PANEL, operation::PASS_THROUGH, button as u8 | state, 0],
            ]);
        }
    }

    /// Asks for the name of the track, its length and how far it is.
    pub fn ask_track(&mut self, output: &mut dyn Send) {
        // Eight zeros mean the track that plays; then two names.
        const NAMES: [u8; 17] = [0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, attribute::TITLE, 0, 0, 0, attribute::ARTIST];
        self.request(kind::STATUS, pdu::ATTRIBUTES, &NAMES, output);
        self.request(kind::STATUS, pdu::PLAY_STATUS, &[], output);
    }

    /// The volume of the box, from 0 to 127, after a change made on the box.
    pub fn set_volume(&mut self, volume: u8, output: &mut dyn Send) {
        let volume = volume & 0x7F;
        if volume != self.volume {
            self.volume = volume;
            if let Some(label) = self.volume_label.take() {
                respond(label, kind::CHANGED, pdu::REGISTER, &[notification::VOLUME, volume], output);
            }
        }
    }

    pub fn receive(&mut self, packet: &[u8], output: &mut dyn Send, notify: &mut dyn FnMut(Event<'_>)) {
        let mut reader = Reader(packet);
        let (Some(header), Some(profile)) = (reader.u8(), reader.array::<2>()) else { return };
        let is_response = header & 0b10 != 0;
        let fragmented = header & 0b1100 != 0;
        let label = header >> 4;
        if profile != REMOTE_CONTROL {
            if !is_response {
                output.send(&[&[label << 4 | 0b11], &profile]);
            }
            return;
        }
        let frame = reader.0;
        let (Some(kind), Some(_subunit), Some(operation)) = (reader.u8(), reader.u8(), reader.u8()) else { return };
        if fragmented {
            return;
        }
        if is_response {
            if operation == operation::VENDOR {
                self.learn(kind & 0xF, reader, output, notify);
            }
            return;
        }
        let mut answer = |parts: &[&[u8]]| {
            let mut packet = Packet::<64>::new();
            packet.u8(label << 4 | 0b10).bytes(&REMOTE_CONTROL);
            for part in parts {
                packet.bytes(part);
            }
            if let Some(packet) = packet.finish() {
                output.send(&[packet]);
            }
        };
        match operation {
            operation::UNIT_INFO => answer(&[&[kind::STABLE, 0xFF, operation, 0x07, PANEL], &BLUETOOTH_SIG]),
            operation::SUBUNIT_INFO => answer(&[&[kind::STABLE, 0xFF, operation, 0x07, PANEL, 0xFF, 0xFF, 0xFF]]),
            operation::PASS_THROUGH => {
                const VOLUME_UP: u8 = 0x41;
                const VOLUME_DOWN: u8 = 0x42;
                match reader.u8() {
                    Some(VOLUME_UP) => notify(Event::VolumeStep(1)),
                    Some(VOLUME_DOWN) => notify(Event::VolumeStep(-1)),
                    _ => {}
                }
                answer(&[&[kind::ACCEPTED], &frame[1..]]);
            }
            operation::VENDOR => self.obey(label, reader, output, notify),
            _ => answer(&[&[kind::NOT_IMPLEMENTED], &frame[1..]]),
        }
    }

    /// A request of the phone.
    fn obey(
        &mut self,
        label: u8,
        reader: Reader<'_>,
        output: &mut dyn Send,
        notify: &mut dyn FnMut(Event<'_>),
    ) {
        let Some(Vendor { pdu, mut body, .. }) = open_vendor(reader) else { return };
        match (pdu, body.u8()) {
            (pdu::CAPABILITIES, Some(2)) => {
                let [a, b, c] = BLUETOOTH_SIG;
                respond(label, kind::STABLE, pdu, &[2, 1, a, b, c], output);
            }
            (pdu::CAPABILITIES, Some(3)) => {
                respond(label, kind::STABLE, pdu, &[3, 1, notification::VOLUME], output);
            }
            (pdu::REGISTER, Some(notification::VOLUME)) => {
                self.volume_label = Some(label);
                respond(label, kind::INTERIM, pdu, &[notification::VOLUME, self.volume], output);
            }
            (pdu::SET_VOLUME, Some(volume)) => {
                self.volume = volume & 0x7F;
                respond(label, kind::ACCEPTED, pdu, &[self.volume], output);
                notify(Event::Volume(self.volume));
            }
            (pdu::CAPABILITIES | pdu::REGISTER | pdu::SET_VOLUME, _) => {
                respond(label, kind::REJECTED, pdu, &[INVALID_PARAMETER], output);
            }
            _ => respond(label, kind::REJECTED, pdu, &[INVALID_COMMAND], output),
        }
    }

    /// An answer or a notification of the phone.
    fn learn(
        &mut self,
        kind: u8,
        reader: Reader<'_>,
        output: &mut dyn Send,
        notify: &mut dyn FnMut(Event<'_>),
    ) {
        let Some(Vendor { pdu, is_cut, mut body }) = open_vendor(reader) else { return };
        if is_cut {
            self.request(kind::CONTROL, pdu::ABORT_CONTINUING, &[pdu], output);
        }
        match (kind, pdu) {
            (kind::STABLE, pdu::CAPABILITIES) => {
                body.take(2);
                for event in body.0 {
                    if matches!(*event, notification::STATUS | notification::TRACK) {
                        self.register(*event, output);
                    }
                }
            }
            (kind::STABLE, pdu::ATTRIBUTES) => {
                let (mut title, mut artist): (&[u8], &[u8]) = (&[], &[]);
                for _ in 0..body.u8().unwrap_or(0) {
                    let (Some([_, _, _, name]), Some(_charset), Some(length)) = (body.array(), body.be16(), body.be16())
                    else {
                        break;
                    };
                    // The end of a long name may be in a packet that is not asked for.
                    let text = body.take(usize::from(length).min(body.0.len())).unwrap_or(&[]);
                    match name {
                        attribute::TITLE => title = text,
                        attribute::ARTIST => artist = text,
                        _ => {}
                    }
                }
                notify(Event::Track { title, artist });
            }
            (kind::STABLE, pdu::PLAY_STATUS) => {
                if let (Some(length), Some(position), Some(status)) = (body.array(), body.array(), body.u8()) {
                    let known = |ms: [u8; 4]| Some(u32::from_be_bytes(ms)).filter(|ms| *ms != u32::MAX);
                    notify(Event::Position { length: known(length), position: known(position), is_playing: status == 1 });
                }
            }
            (kind::INTERIM | kind::CHANGED, pdu::REGISTER) => {
                let Some(event @ (notification::STATUS | notification::TRACK)) = body.u8() else { return };
                if event == notification::TRACK {
                    notify(Event::TrackChanged);
                } else if let Some(status) = body.u8() {
                    notify(Event::Playing(status == 1));
                }
                // A notification is sent once, then has to be asked for again.
                if kind == kind::CHANGED {
                    self.register(event, output);
                }
            }
            _ => {}
        }
    }

    fn register(&mut self, event: u8, output: &mut dyn Send) {
        self.request(kind::NOTIFY, pdu::REGISTER, &[event, 0, 0, 0, 0], output);
    }

    fn request(&mut self, kind: u8, pdu: u8, body: &[u8], output: &mut dyn Send) {
        let label = self.next_label();
        send_vendor(label << 4, kind, pdu, body, output);
    }

    fn next_label(&mut self) -> u8 {
        self.label = (self.label + 1) & 0xF;
        self.label
    }
}

struct Vendor<'a> {
    pdu: u8,
    /// More packets would follow this one.
    is_cut: bool,
    body: Reader<'a>,
}

fn open_vendor<'a>(mut reader: Reader<'a>) -> Option<Vendor<'a>> {
    if reader.array::<3>()? != BLUETOOTH_SIG {
        return None;
    }
    let pdu = reader.u8()?;
    let is_cut = reader.u8()? & 0b11 != 0;
    let length = usize::from(reader.be16()?);
    Some(Vendor { pdu, is_cut, body: Reader(&reader.0[..length.min(reader.0.len())]) })
}

fn respond(label: u8, kind: u8, pdu: u8, body: &[u8], output: &mut dyn Send) {
    send_vendor(label << 4 | 0b10, kind, pdu, body, output);
}

fn send_vendor(header: u8, kind: u8, pdu: u8, body: &[u8], output: &mut dyn Send) {
    let [high, low] = (body.len() as u16).to_be_bytes();
    output.send(&[
        &[header],
        &REMOTE_CONTROL,
        &[kind, PANEL, operation::VENDOR],
        &BLUETOOTH_SIG,
        &[pdu, 0, high, low],
        body,
    ]);
}
