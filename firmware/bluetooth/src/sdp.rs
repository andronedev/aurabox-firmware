//! Tells phones which services the box has (SDP).

use crate::host::Send;
use crate::rfcomm;
use crate::wire::{Packet, Reader};

enum Element {
    U8(u8),
    U16(u16),
    U32(u32),
    Uuid(u16),
    Text(&'static str),
    Sequence(&'static [Element]),
}

use Element::{Sequence, Text, U8, U16, U32, Uuid};

struct Record {
    handle: u32,
    /// Sorted by identifier, as the answers have to be.
    attributes: &'static [(u16, Element)],
}

const CLASSES: u16 = 0x0001;
const HANDLE: u16 = 0x0000;
const PROTOCOLS: u16 = 0x0004;
const BROWSE_GROUPS: u16 = 0x0005;
const PROFILES: u16 = 0x0009;
const NAME: u16 = 0x0100;
const FEATURES: u16 = 0x0311;

const L2CAP: Element = Uuid(0x0100);
const RFCOMM: Element = Uuid(0x0003);
const AVCTP: Element = Uuid(0x0017);
const AVDTP: Element = Uuid(0x0019);
const PUBLIC: Element = Sequence(&[Uuid(0x1002)]);

const SINK: u16 = 0x110B;
const REMOTE_TARGET: u16 = 0x110C;
const ADVANCED_AUDIO: u16 = 0x110D;
const REMOTE: u16 = 0x110E;
const REMOTE_CONTROLLER: u16 = 0x110F;
const SERIAL: u16 = 0x1101;

/// The services announced in the answer to an inquiry.
#[cfg(not(feature = "calls"))]
pub const SERVICES: &[u16] = &[SINK, REMOTE_TARGET, REMOTE, SERIAL];
#[cfg(feature = "calls")]
pub const SERVICES: &[u16] = &[SINK, REMOTE_TARGET, REMOTE, SERIAL, HANDS_FREE];

#[cfg(feature = "calls")]
const HANDS_FREE: u16 = 0x111E;
#[cfg(feature = "calls")]
const GENERIC_AUDIO: u16 = 0x1203;

const RECORDS: &[Record] = &[
    Record {
        handle: 0x1_0001,
        attributes: &[
            (HANDLE, U32(0x1_0001)),
            (CLASSES, Sequence(&[Uuid(SINK)])),
            (PROTOCOLS, Sequence(&[Sequence(&[L2CAP, U16(0x0019)]), Sequence(&[AVDTP, U16(0x0103)])])),
            (BROWSE_GROUPS, PUBLIC),
            (PROFILES, Sequence(&[Sequence(&[Uuid(ADVANCED_AUDIO), U16(0x0103)])])),
            (NAME, Text("Music")),
            // Speaker.
            (FEATURES, U16(0x0002)),
        ],
    },
    Record {
        handle: 0x1_0002,
        attributes: &[
            (HANDLE, U32(0x1_0002)),
            (CLASSES, Sequence(&[Uuid(REMOTE_TARGET)])),
            (PROTOCOLS, Sequence(&[Sequence(&[L2CAP, U16(0x0017)]), Sequence(&[AVCTP, U16(0x0104)])])),
            (BROWSE_GROUPS, PUBLIC),
            (PROFILES, Sequence(&[Sequence(&[Uuid(REMOTE), U16(0x0105)])])),
            (NAME, Text("Volume")),
            // Category 2, amplifier: what allows the phone to set our volume.
            (FEATURES, U16(0x0002)),
        ],
    },
    Record {
        handle: 0x1_0003,
        attributes: &[
            (HANDLE, U32(0x1_0003)),
            (CLASSES, Sequence(&[Uuid(REMOTE), Uuid(REMOTE_CONTROLLER)])),
            (PROTOCOLS, Sequence(&[Sequence(&[L2CAP, U16(0x0017)]), Sequence(&[AVCTP, U16(0x0104)])])),
            (BROWSE_GROUPS, PUBLIC),
            (PROFILES, Sequence(&[Sequence(&[Uuid(REMOTE), U16(0x0105)])])),
            (NAME, Text("Buttons")),
            // Category 1, player.
            (FEATURES, U16(0x0001)),
        ],
    },
    Record {
        handle: 0x1_0004,
        attributes: &[
            (HANDLE, U32(0x1_0004)),
            (CLASSES, Sequence(&[Uuid(SERIAL)])),
            (PROTOCOLS, Sequence(&[Sequence(&[L2CAP]), Sequence(&[RFCOMM, U8(rfcomm::PORT)])])),
            (BROWSE_GROUPS, PUBLIC),
            (PROFILES, Sequence(&[Sequence(&[Uuid(SERIAL), U16(0x0102)])])),
            (NAME, Text("Control")),
        ],
    },
    #[cfg(feature = "calls")]
    Record {
        handle: 0x1_0005,
        attributes: &[
            (HANDLE, U32(0x1_0005)),
            (CLASSES, Sequence(&[Uuid(HANDS_FREE), Uuid(GENERIC_AUDIO)])),
            (PROTOCOLS, Sequence(&[Sequence(&[L2CAP]), Sequence(&[RFCOMM, U8(crate::calls::PORT)])])),
            (BROWSE_GROUPS, PUBLIC),
            (PROFILES, Sequence(&[Sequence(&[Uuid(HANDS_FREE), U16(0x0106)])])),
            (NAME, Text("Calls")),
            // The phone may set the volume.
            (FEATURES, U16(0x0010)),
        ],
    },
];

type Body = Packet<640>;

impl Element {
    fn write(&self, body: &mut Body) {
        match self {
            U8(value) => body.u8(0x08).u8(*value),
            U16(value) => body.u8(0x09).be16(*value),
            U32(value) => body.u8(0x0A).be32(*value),
            Uuid(value) => body.u8(0x19).be16(*value),
            Text(value) => body.u8(0x25).u8(value.len() as u8).bytes(value.as_bytes()),
            Sequence(items) => return write_sequence(body, |body| items.iter().for_each(|item| item.write(body))),
        };
    }

    fn contains(&self, uuid: u16) -> bool {
        match self {
            Uuid(own) => *own == uuid,
            Sequence(items) => items.iter().any(|item| item.contains(uuid)),
            _ => false,
        }
    }
}

fn write_sequence(body: &mut Body, write: impl FnOnce(&mut Body)) {
    let start = body.len();
    body.u8(0x36).be16(0);
    write(body);
    let length = body.len().saturating_sub(start + 3) as u16;
    body.patch(start + 1, &length.to_be_bytes());
}

/// The type of an element, its size, and what it contains.
fn read_element<'a>(reader: &mut Reader<'a>) -> Option<(u8, Reader<'a>)> {
    let head = reader.u8()?;
    let length = match head & 7 {
        5 => reader.u8()?.into(),
        6 => reader.be16()?.into(),
        7 => reader.be32()? as usize,
        size => 1 << size,
    };
    Some((head >> 3, Reader(reader.take(length)?)))
}

const UUID: u8 = 3;
const NUMBER: u8 = 1;

/// A 16-bit identifier, also when written in its longer forms.
fn read_uuid(value: &[u8]) -> Option<u16> {
    const BASE: [u8; 12] = [0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB];
    match *value {
        [high, low] | [0, 0, high, low] => Some(u16::from_be_bytes([high, low])),
        [0, 0, high, low, ref base @ ..] if *base == BASE => Some(u16::from_be_bytes([high, low])),
        _ => None,
    }
}

/// A record matches when it holds every identifier asked for.
fn matches(record: &Record, mut pattern: Reader<'_>) -> bool {
    while !pattern.is_empty() {
        let Some((UUID, value)) = read_element(&mut pattern) else { return false };
        let Some(uuid) = read_uuid(value.0) else { return false };
        if !record.attributes.iter().any(|(_, element)| element.contains(uuid)) {
            return false;
        }
    }
    true
}

fn is_wanted(attribute: u16, mut wanted: Reader<'_>) -> bool {
    while let Some((NUMBER, value)) = read_element(&mut wanted) {
        let range = match *value.0 {
            [a, b] => u16::from_be_bytes([a, b])..=u16::from_be_bytes([a, b]),
            [a, b, c, d] => u16::from_be_bytes([a, b])..=u16::from_be_bytes([c, d]),
            _ => return false,
        };
        if range.contains(&attribute) {
            return true;
        }
    }
    false
}

fn write_attributes(record: &Record, wanted: Reader<'_>, body: &mut Body) {
    write_sequence(body, |body| {
        for (attribute, element) in record.attributes {
            if is_wanted(*attribute, wanted) {
                U16(*attribute).write(body);
                element.write(body);
            }
        }
    });
}

const ERROR: u8 = 1;
const SEARCH: u8 = 2;
const ATTRIBUTES: u8 = 4;
const SEARCH_ATTRIBUTES: u8 = 6;

const BAD_HANDLE: u16 = 2;
const BAD_REQUEST: u16 = 3;
const BAD_CONTINUATION: u16 = 5;

/// `mtu` is the longest packet the phone takes. Long answers are cut: the phone
/// asks for the rest by sending back how much it already has.
pub fn receive(packet: &[u8], mtu: usize, output: &mut dyn Send) {
    let mut reader = Reader(packet);
    let (Some(request), Some(transaction), Some(_length)) = (reader.u8(), reader.be16(), reader.be16()) else {
        return;
    };
    let [high, low] = transaction.to_be_bytes();
    if let Err(error) = answer(request, reader, mtu, &mut |header, body, continuation| {
        let [length_high, length_low] = ((header.len() + body.len() + continuation.len()) as u16).to_be_bytes();
        output.send(&[&[request + 1, high, low, length_high, length_low], header, body, continuation]);
    }) {
        let [error_high, error_low] = error.to_be_bytes();
        output.send(&[&[ERROR, high, low, 0, 2, error_high, error_low]]);
    }
}

fn answer(
    request: u8,
    mut reader: Reader<'_>,
    mtu: usize,
    reply: &mut dyn FnMut(&[u8], &[u8], &[u8]),
) -> Result<(), u16> {
    let mut body = Body::new();
    let most;
    if request == SEARCH {
        let (_, pattern) = read_element(&mut reader).ok_or(BAD_REQUEST)?;
        let mut count = 0;
        for record in RECORDS.iter().filter(|record| matches(record, pattern)) {
            body.be32(record.handle);
            count += 1;
        }
        let handles = body.finish().ok_or(BAD_REQUEST)?;
        reply(&[0, count, 0, count], handles, &[0]);
        return Ok(());
    }
    match request {
        ATTRIBUTES => {
            let handle = reader.be32().ok_or(BAD_REQUEST)?;
            let record = RECORDS.iter().find(|record| record.handle == handle).ok_or(BAD_HANDLE)?;
            most = reader.be16().ok_or(BAD_REQUEST)?.into();
            let (_, wanted) = read_element(&mut reader).ok_or(BAD_REQUEST)?;
            write_attributes(record, wanted, &mut body);
        }
        SEARCH_ATTRIBUTES => {
            let (_, pattern) = read_element(&mut reader).ok_or(BAD_REQUEST)?;
            most = reader.be16().ok_or(BAD_REQUEST)?.into();
            let (_, wanted) = read_element(&mut reader).ok_or(BAD_REQUEST)?;
            write_sequence(&mut body, |body| {
                for record in RECORDS.iter().filter(|record| matches(record, pattern)) {
                    write_attributes(record, wanted, body);
                }
            });
        }
        _ => return Err(BAD_REQUEST),
    }

    let body = body.finish().ok_or(BAD_REQUEST)?;
    let sent = match reader.0 {
        [] | [0] => 0,
        [2, high, low] => u16::from_be_bytes([*high, *low]).into(),
        _ => return Err(BAD_CONTINUATION),
    };
    let rest = body.get(sent..).ok_or(BAD_CONTINUATION)?;
    const OVERHEAD: usize = 5 + 2 + 3;
    let length = rest.len().min(most).min(mtu.saturating_sub(OVERHEAD));
    let [high, low] = ((sent + length) as u16).to_be_bytes();
    let continuation: &[u8] = if length == rest.len() { &[0] } else { &[2, high, low] };
    reply(&(length as u16).to_be_bytes(), &rest[..length], continuation);
    Ok(())
}
