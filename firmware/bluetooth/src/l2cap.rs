//! Channels of a link (L2CAP, basic mode).

use crate::host::{HOME, Send};
use crate::queue::Queue;
use crate::wire::{Packet, Reader};

/// The longest packet we take: with its header it fills the largest radio packet.
pub const MTU: usize = 1017;
const DEFAULT_MTU: u16 = 672;
const CHANNELS: usize = 8;
const FIRST: u16 = 0x40;
const SIGNALLING: u16 = 1;

pub const ACL_ROOM: usize = if cfg!(feature = "calls") { 2048 } else { 3072 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Directory,
    Serial,
    Remote,
    Stream,
    Music,
    Home,
}

impl Service {
    const DIRECTORY: u16 = 0x0001;
    const SERIAL: u16 = 0x0003;
    const REMOTE: u16 = 0x0017;
    const STREAM: u16 = 0x0019;

    fn port(self) -> u16 {
        match self {
            Self::Directory => Self::DIRECTORY,
            Self::Serial => Self::SERIAL,
            Self::Remote => Self::REMOTE,
            Self::Stream | Self::Music => Self::STREAM,
            Self::Home => HOME,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Asked by the other side, kept waiting until the link is encrypted.
    Held { request: u8 },
    /// Asked by us.
    Requested,
    Configuring { ours: bool, theirs: bool },
    Open,
}

#[derive(Clone, Copy)]
struct Channel {
    state: State,
    service: Service,
    /// The number of the channel on the other side.
    remote: u16,
    mtu: u16,
}

pub enum Change {
    Opened(Service),
    Closed(Service),
    /// A channel waits for the link to be encrypted.
    NeedsEncryption,
}

pub struct Channels {
    slots: [Option<Channel>; CHANNELS],
    identifier: u8,
}

mod code {
    pub const REJECT: u8 = 0x01;
    pub const CONNECT: u8 = 0x02;
    pub const CONNECTED: u8 = 0x03;
    pub const CONFIGURE: u8 = 0x04;
    pub const CONFIGURED: u8 = 0x05;
    pub const DISCONNECT: u8 = 0x06;
    pub const DISCONNECTED: u8 = 0x07;
    pub const ECHO: u8 = 0x08;
    pub const ECHOED: u8 = 0x09;
    pub const INFORMATION: u8 = 0x0A;
    pub const INFORMED: u8 = 0x0B;
}

mod result {
    pub const SUCCESS: u16 = 0;
    pub const PENDING: u16 = 1;
    pub const BAD_PORT: u16 = 2;
    pub const NO_ROOM: u16 = 4;
}

/// Writes towards one channel of one link.
pub struct Output<'a> {
    pub queue: &'a mut Queue<ACL_ROOM>,
    pub handle: u16,
    /// The longest packet the radio takes.
    pub fragment: usize,
    pub channel: u16,
    pub mtu: u16,
}

impl Send for Output<'_> {
    fn send(&mut self, parts: &[&[u8]]) -> bool {
        const FIRST: u16 = 0b10 << 12;
        const NEXT: u16 = 0b01 << 12;
        let length: usize = parts.iter().map(|part| part.len()).sum();
        let whole = length + 4;
        let fragments = whole.div_ceil(self.fragment);
        if length > self.mtu.into() || whole + fragments * 6 > self.queue.room() {
            return false;
        }
        let ([a, b], [c, d]) = ((length as u16).to_le_bytes(), self.channel.to_le_bytes());
        let header = [a, b, c, d];
        let mut bytes = header.iter().chain(parts.iter().copied().flatten()).copied();
        for start in (0..whole).step_by(self.fragment) {
            let size = (whole - start).min(self.fragment);
            let flags = if start == 0 { FIRST } else { NEXT };
            let ([a, b], [c, d]) = ((self.handle | flags).to_le_bytes(), (size as u16).to_le_bytes());
            self.queue.push(4 + size, [a, b, c, d].into_iter().chain(bytes.by_ref().take(size)));
        }
        true
    }
}

impl Channels {
    pub const fn new() -> Self {
        Self { slots: [None; CHANNELS], identifier: 0 }
    }

    fn find(&self, service: Service) -> Option<&Channel> {
        self.slots.iter().flatten().find(|channel| channel.service == service)
    }

    pub fn has(&self, service: Service) -> bool {
        self.find(service).is_some()
    }

    /// Where to write to a service, and how much at a time.
    pub fn route(&self, service: Service) -> Option<(u16, u16)> {
        self.find(service).filter(|channel| channel.state == State::Open).map(|channel| (channel.remote, channel.mtu))
    }

    /// What arrives on one of our numbers.
    pub fn service(&self, number: u16) -> Option<Service> {
        let slot = usize::from(number.checked_sub(FIRST)?);
        let channel = self.slots.get(slot)?.as_ref()?;
        (channel.state == State::Open).then_some(channel.service)
    }

    fn next_identifier(&mut self) -> u8 {
        self.identifier = self.identifier % 0xFF + 1;
        self.identifier
    }

    pub fn open(&mut self, service: Service, output: &mut Output<'_>) -> bool {
        let Some(slot) = self.slots.iter().position(Option::is_none) else { return false };
        let channel = Channel { state: State::Requested, service, remote: 0, mtu: DEFAULT_MTU };
        self.slots[slot] = Some(channel);
        let identifier = self.next_identifier();
        signal(output, code::CONNECT, identifier, &[service.port(), FIRST + slot as u16], &[])
    }

    /// Lets in the channels that were waiting for the link to be encrypted.
    pub fn encrypted(&mut self, output: &mut Output<'_>) {
        for slot in 0..CHANNELS {
            if let Some(Channel { state: State::Held { request }, remote, .. }) = self.slots[slot] {
                self.accept(slot, request, remote, output);
            }
        }
    }

    fn accept(&mut self, slot: usize, request: u8, remote: u16, output: &mut Output<'_>) {
        signal(output, code::CONNECTED, request, &[FIRST + slot as u16, remote, result::SUCCESS, 0], &[]);
        self.configure(slot, output);
    }

    fn configure(&mut self, slot: usize, output: &mut Output<'_>) {
        const MTU_OPTION: u16 = 0x0201;
        if let Some(channel) = &mut self.slots[slot] {
            channel.state = State::Configuring { ours: false, theirs: false };
            let remote = channel.remote;
            let identifier = self.next_identifier();
            signal(output, code::CONFIGURE, identifier, &[remote, 0, MTU_OPTION, MTU as u16], &[]);
        }
    }

    /// Handles a packet of the signalling channel, which may hold several commands.
    pub fn receive(
        &mut self,
        packet: &[u8],
        encrypted: bool,
        accepts_music: bool,
        output: &mut Output<'_>,
        changed: &mut dyn FnMut(Change),
    ) {
        let mut reader = Reader(packet);
        while let (Some(code), Some(identifier), Some(length)) = (reader.u8(), reader.u8(), reader.le16()) {
            let Some(body) = reader.take(length.into()) else { return };
            let known = self.obey(code, identifier, Reader(body), encrypted, accepts_music, output, changed);
            if known.is_none() {
                const NOT_UNDERSTOOD: u16 = 0;
                signal(output, code::REJECT, identifier, &[NOT_UNDERSTOOD], &[]);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn obey(
        &mut self,
        code: u8,
        identifier: u8,
        mut body: Reader<'_>,
        encrypted: bool,
        accepts_music: bool,
        output: &mut Output<'_>,
        changed: &mut dyn FnMut(Change),
    ) -> Option<()> {
        match code {
            code::CONNECT => {
                let (port, remote) = (body.le16()?, body.le16()?);
                let service = match port {
                    Service::DIRECTORY => Some(Service::Directory),
                    Service::SERIAL => Some(Service::Serial),
                    Service::REMOTE => Some(Service::Remote),
                    Service::STREAM if self.has(Service::Stream) => accepts_music.then_some(Service::Music),
                    Service::STREAM => Some(Service::Stream),
                    HOME => Some(Service::Home),
                    _ => None,
                };
                let refuse = |output: &mut Output<'_>, why| {
                    signal(output, code::CONNECTED, identifier, &[0, remote, why, 0], &[]);
                };
                let Some(service) = service else {
                    refuse(output, result::BAD_PORT);
                    return Some(());
                };
                let free = self.slots.iter().position(Option::is_none);
                let already_open = service != Service::Directory && self.has(service);
                let (Some(slot), false) = (free, already_open) else {
                    refuse(output, result::NO_ROOM);
                    return Some(());
                };
                let state = State::Held { request: identifier };
                self.slots[slot] = Some(Channel { state, service, remote, mtu: DEFAULT_MTU });
                if encrypted || service == Service::Directory {
                    self.accept(slot, identifier, remote, output);
                } else {
                    const AUTHENTICATION: u16 = 1;
                    let answer = [FIRST + slot as u16, remote, result::PENDING, AUTHENTICATION];
                    signal(output, code::CONNECTED, identifier, &answer, &[]);
                    changed(Change::NeedsEncryption);
                }
            }
            code::CONNECTED => {
                let (remote, own, result) = (body.le16()?, body.le16()?, body.le16()?);
                let slot = self.slot(own)?;
                let channel = self.slots[slot].as_mut()?;
                if channel.state != State::Requested || result == result::PENDING {
                    return Some(());
                }
                if result == result::SUCCESS {
                    channel.remote = remote;
                    self.configure(slot, output);
                } else {
                    let service = channel.service;
                    self.slots[slot] = None;
                    changed(Change::Closed(service));
                }
            }
            code::CONFIGURE => {
                let (own, flags) = (body.le16()?, body.le16()?);
                let Some(slot) = self.slot(own) else {
                    const BAD_CHANNEL: u16 = 2;
                    signal(output, code::REJECT, identifier, &[BAD_CHANNEL, own, 0], &[]);
                    return Some(());
                };
                let channel = self.slots[slot].as_mut()?;
                let remote = channel.remote;
                let wanted = Options::read(body)?;
                if let Some(mtu) = wanted.mtu {
                    channel.mtu = mtu;
                }
                if !wanted.is_basic {
                    const UNACCEPTABLE: u16 = 1;
                    const BASIC_MODE: [u8; 11] = [4, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                    signal(output, code::CONFIGURED, identifier, &[remote, 0, UNACCEPTABLE], &BASIC_MODE);
                    return Some(());
                }
                const CONTINUES: u16 = 1;
                signal(output, code::CONFIGURED, identifier, &[remote, flags & CONTINUES, result::SUCCESS], &[]);
                if flags & CONTINUES == 0 {
                    self.agree(slot, false, changed);
                }
            }
            code::CONFIGURED => {
                const PENDING: u16 = 4;
                let (own, _flags, result) = (body.le16()?, body.le16()?, body.le16()?);
                let slot = self.slot(own)?;
                match result {
                    result::SUCCESS => self.agree(slot, true, changed),
                    PENDING => {}
                    // Our only wish is the length of packets; without it the default applies.
                    _ => {
                        let remote = self.slots[slot]?.remote;
                        let identifier = self.next_identifier();
                        signal(output, code::CONFIGURE, identifier, &[remote, 0], &[]);
                    }
                }
            }
            code::DISCONNECT => {
                let (own, remote) = (body.le16()?, body.le16()?);
                signal(output, code::DISCONNECTED, identifier, &[own, remote], &[]);
                self.remove(own, changed);
            }
            code::DISCONNECTED => {
                let (_remote, own) = (body.le16()?, body.le16()?);
                self.remove(own, changed);
            }
            code::ECHO => {
                signal(output, code::ECHOED, identifier, &[], body.0);
            }
            code::INFORMATION => {
                const FEATURES: u16 = 2;
                const FIXED_CHANNELS: u16 = 3;
                const NOT_SUPPORTED: u16 = 1;
                let kind = body.le16()?;
                match kind {
                    FEATURES => signal(output, code::INFORMED, identifier, &[kind, 0], &[0x80, 0, 0, 0]),
                    FIXED_CHANNELS => {
                        signal(output, code::INFORMED, identifier, &[kind, 0], &[0b10, 0, 0, 0, 0, 0, 0, 0])
                    }
                    _ => signal(output, code::INFORMED, identifier, &[kind, NOT_SUPPORTED], &[]),
                };
            }
            code::REJECT | code::ECHOED | code::INFORMED => {}
            _ => return None,
        }
        Some(())
    }

    fn slot(&self, number: u16) -> Option<usize> {
        let slot = usize::from(number.checked_sub(FIRST)?);
        self.slots.get(slot)?.is_some().then_some(slot)
    }

    fn remove(&mut self, number: u16, changed: &mut dyn FnMut(Change)) {
        if let Some(channel) = self.slot(number).and_then(|slot| self.slots[slot].take()) {
            changed(Change::Closed(channel.service));
        }
    }

    /// One of the two directions is settled; the channel opens once both are.
    fn agree(&mut self, slot: usize, our_side: bool, changed: &mut dyn FnMut(Change)) {
        let Some(channel) = &mut self.slots[slot] else { return };
        if let State::Configuring { ours, theirs } = &mut channel.state {
            if our_side { *ours = true } else { *theirs = true }
            if *ours && *theirs {
                channel.state = State::Open;
                changed(Change::Opened(channel.service));
            }
        }
    }
}

struct Options {
    mtu: Option<u16>,
    is_basic: bool,
}

impl Options {
    fn read(mut body: Reader<'_>) -> Option<Self> {
        const MTU: u8 = 1;
        const MODE: u8 = 4;
        let mut options = Self { mtu: None, is_basic: true };
        while !body.is_empty() {
            let kind = body.u8()? & 0x7F;
            let length = body.u8()?;
            let mut value = Reader(body.take(length.into())?);
            match kind {
                MTU => options.mtu = value.le16(),
                MODE => options.is_basic = value.u8() == Some(0),
                _ => {}
            }
        }
        Some(options)
    }
}

fn signal(output: &mut Output<'_>, code: u8, identifier: u8, numbers: &[u16], rest: &[u8]) -> bool {
    let mut body = Packet::<8>::new();
    for number in numbers {
        body.le16(*number);
    }
    let Some(body) = body.finish() else { return false };
    let [low, high] = ((body.len() + rest.len()) as u16).to_le_bytes();
    let mut output = Output {
        queue: &mut *output.queue,
        handle: output.handle,
        fragment: output.fragment,
        channel: SIGNALLING,
        mtu: DEFAULT_MTU,
    };
    output.send(&[&[code, identifier, low, high], body, rest])
}
