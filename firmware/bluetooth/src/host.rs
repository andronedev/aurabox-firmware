//! Puts the layers together: radio set-up, pairing, links, and what they carry.

use crate::avdtp::{self, Endpoint, Format, Media, Sink};
use crate::avrcp::{Button, Remote};
#[cfg(feature = "calls")]
use crate::calls::{Call, Request};
use crate::hci::{self, error, event};
use crate::l2cap::{ACL_ROOM, Change, Channels, MTU, Output, Service};
use crate::queue::Queue;
use crate::rfcomm::Serial;
use crate::wire::{Packet, Reader};
use crate::{Address, LinkKey, sdp};

/// The private channel of the home, among the numbers left free by the standard.
pub const HOME: u16 = 0x1001;

/// A phone and the home, or two phones.
pub const LINKS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkId(pub u8);

pub trait Send {
    /// Sends all the parts as one packet, or nothing.
    fn send(&mut self, parts: &[&[u8]]) -> bool;
}

/// What happens on a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Connected(Address),
    Disconnected(Address),
    /// Encrypted with a known key: nothing private happens before this.
    Secured,
    Paired { address: Address, key: LinkKey },
    StreamConfigured(Format),
    StreamStarted,
    StreamSuspended,
    StreamClosed,
    Media(Media<'a>),
    /// Set by the phone, from 0 to 127.
    Volume(u8),
    VolumeStep(i8),
    Playing(bool),
    /// Another track, or the same from its start: time to ask for it.
    TrackChanged,
    /// Names in UTF-8, maybe cut; empty when the phone does not know.
    Track { title: &'a [u8], artist: &'a [u8] },
    /// In milliseconds.
    Position { length: Option<u32>, position: Option<u32>, is_playing: bool },
    SerialOpened,
    SerialClosed,
    Serial(&'a [u8]),
    HomeOpened,
    HomeClosed,
    Home(&'a [u8]),
    #[cfg(feature = "calls")]
    Call(Call),
    /// The sound of a call: 16 bits, 8 kHz, in both directions.
    #[cfg(feature = "calls")]
    VoiceStarted,
    #[cfg(feature = "calls")]
    VoiceStopped,
    #[cfg(feature = "calls")]
    Voice(&'a [u8]),
}

/// What happens to the radio itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Ready { address: Address, version: u8 },
    /// Nobody answered `connect`.
    Unreachable(Address),
    /// The radio no longer answers and has to be restarted.
    Lost,
}

pub trait App {
    /// The key kept from an earlier pairing.
    fn key(&mut self, address: Address) -> Option<LinkKey>;
    fn event(&mut self, link: LinkId, event: Event<'_>);
    fn notice(&mut self, notice: Notice);
}

pub struct Settings {
    pub name: &'static str,
    /// The formats the box can play, the best first.
    pub endpoints: &'static [Endpoint],
    /// From reception to sound, in tenths of a millisecond.
    pub delay: u16,
}

/// Loudspeaker, rendering, audio: what gives the box its icon on phones.
const CLASS: [u8; 3] = [0x14, 0x04, 0x24];

const COMMAND_TIMEOUT: u32 = 3_000;
/// How long the phone gets to open the remote control channel by itself.
const REMOTE_DELAY: u32 = 1_000;

struct Link {
    address: Address,
    handle: Option<u16>,
    /// The box called: it leads the pairing and opens the channels.
    outgoing: bool,
    authenticating: bool,
    encrypted: bool,
    /// Packets given to the radio and not sent yet.
    in_flight: u8,
    remote_due: Option<u32>,
    received: [u8; MTU + 4],
    received_length: usize,
    channels: Channels,
    sink: Sink,
    remote: Remote,
    serial: Serial,
}

impl Link {
    const fn new() -> Self {
        Self {
            address: Address([0; 6]),
            handle: None,
            outgoing: false,
            authenticating: false,
            encrypted: false,
            in_flight: 0,
            remote_due: None,
            received: [0; MTU + 4],
            received_length: 0,
            channels: Channels::new(),
            sink: Sink::new(),
            remote: Remote::new(),
            serial: Serial::new(),
        }
    }

    fn begin(&mut self, address: Address, outgoing: bool) {
        *self = Self { address, outgoing, ..Self::new() };
    }

    fn is_free(&self) -> bool {
        self.handle.is_none() && self.address == Address::default()
    }
}

struct Outgoing {
    /// The names, of 250 bytes, are among the first ones.
    commands: Queue<768>,
    packets: Queue<ACL_ROOM>,
    /// The longest packet the radio takes, and how many it still has room for.
    fragment: usize,
    room: u8,
}

impl Outgoing {
    fn command(&mut self, opcode: u16, parameters: &[u8]) {
        let [low, high] = opcode.to_le_bytes();
        let header = [low, high, parameters.len() as u8];
        self.commands.push(3 + parameters.len(), header.into_iter().chain(parameters.iter().copied()));
    }

    fn with_handle(&mut self, opcode: u16, handle: u16, rest: &[u8]) {
        let mut parameters = Packet::<8>::new();
        parameters.le16(handle).bytes(rest);
        if let Some(parameters) = parameters.finish() {
            self.command(opcode, parameters);
        }
    }

    fn with_address(&mut self, opcode: u16, address: Address, rest: &[u8]) {
        let mut parameters = Packet::<32>::new();
        parameters.bytes(&address.0).bytes(rest);
        if let Some(parameters) = parameters.finish() {
            self.command(opcode, parameters);
        }
    }

    fn to(&mut self, handle: u16, (channel, mtu): (u16, u16)) -> Output<'_> {
        Output { queue: &mut self.packets, handle, fragment: self.fragment, channel, mtu }
    }
}

pub struct Host {
    settings: Settings,
    links: [Link; LINKS],
    out: Outgoing,
    now: u32,
    /// The command the radio has not answered yet, and since when.
    waiting: Option<(u16, u32)>,
    is_ready: bool,
    is_lost: bool,
    accepts_pairing: bool,
    is_reachable: bool,
    address: Address,
    version: u8,
    /// The voice link and the phone it belongs to.
    #[cfg(feature = "calls")]
    voice: Option<(u16, LinkId)>,
}

const SIGNALLING: (u16, u16) = (1, 672);

impl Host {
    pub const fn new(settings: Settings) -> Self {
        Self {
            settings,
            links: [const { Link::new() }; LINKS],
            out: Outgoing { commands: Queue::new(), packets: Queue::new(), fragment: 310, room: 0 },
            now: 0,
            waiting: None,
            is_ready: false,
            is_lost: false,
            accepts_pairing: false,
            is_reachable: true,
            address: Address([0; 6]),
            version: 0,
            #[cfg(feature = "calls")]
            voice: None,
        }
    }

    /// Sets the radio up. To call once it takes commands, and again after `Notice::Lost`.
    pub fn start(&mut self, now: u32) {
        self.now = now;
        self.links = [const { Link::new() }; LINKS];
        self.out.commands.clear();
        self.out.packets.clear();
        self.out.room = 0;
        self.waiting = None;
        self.is_ready = false;
        self.is_lost = false;
        #[cfg(feature = "calls")]
        {
            self.voice = None;
        }

        const INTERLACED: u8 = 1;
        const ALL_BUT_LOW_ENERGY: [u8; 8] = [0xFF, 0xFF, 0xFB, 0xFF, 0x07, 0xF8, 0xBF, 0x1D];
        const SECURE_CONNECTIONS_PAGE: u8 = 2;
        let out = &mut self.out;
        out.command(hci::RESET, &[]);
        out.command(hci::READ_VERSION, &[]);
        out.command(hci::READ_ADDRESS, &[]);
        out.command(hci::READ_BUFFER_SIZE, &[]);
        out.command(hci::SET_EVENT_MASK, &ALL_BUT_LOW_ENERGY);
        out.command(hci::WRITE_SIMPLE_PAIRING, &[1]);
        out.command(hci::READ_EXTENDED_FEATURES, &[SECURE_CONNECTIONS_PAGE]);
        out.command(hci::WRITE_CLASS, &CLASS);
        // Role switch and sniff, which lets a quiet link rest.
        out.command(hci::DEFAULT_LINK_POLICY, &[0b101, 0]);
        out.command(hci::WRITE_PAGE_SCAN_TYPE, &[INTERLACED]);
        out.command(hci::WRITE_INQUIRY_SCAN_TYPE, &[INTERLACED]);
        self.write_name();
    }

    fn write_name(&mut self) {
        let name = self.settings.name.as_bytes();
        let mut parameters = [0; 248];
        let length = name.len().min(parameters.len());
        parameters[..length].copy_from_slice(&name[..length]);
        self.out.command(hci::WRITE_NAME, &parameters);

        const COMPLETE_SERVICES: u8 = 0x03;
        const COMPLETE_NAME: u8 = 0x09;
        let mut response = Packet::<241>::new();
        response.u8(0).u8(length as u8 + 1).u8(COMPLETE_NAME).bytes(&name[..length]);
        response.u8(1 + 2 * sdp::SERVICES.len() as u8).u8(COMPLETE_SERVICES);
        for service in sdp::SERVICES {
            response.le16(*service);
        }
        while response.len() < 241 {
            response.u8(0);
        }
        if let Some(response) = response.finish() {
            self.out.command(hci::WRITE_INQUIRY_RESPONSE, response);
        }
    }

    /// Whether known phones may connect, and whether new ones may see the box and pair.
    pub fn open_to(&mut self, known: bool, new: bool) {
        if (known, new) != (self.is_reachable, self.accepts_pairing) {
            self.is_reachable = known;
            self.accepts_pairing = new;
            if self.is_ready {
                self.write_scan();
            }
        }
    }

    pub fn accepts_pairing(&self) -> bool {
        self.accepts_pairing
    }

    /// The radio listens for calls in short windows. More often when nobody is
    /// connected, for a quick answer; rarely during music, which needs the air time.
    fn write_scan(&mut self) {
        let is_alone = self.links.iter().all(Link::is_free);
        let (interval, window): (u16, u16) = if is_alone { (0x0100, 0x0012) } else { (0x0800, 0x0012) };
        let ([a, b], [c, d]) = (interval.to_le_bytes(), window.to_le_bytes());
        self.out.command(hci::WRITE_PAGE_SCAN, &[a, b, c, d]);
        self.out.command(hci::WRITE_INQUIRY_SCAN, &[a, b, c, d]);
        let has_room = self.links.iter().any(Link::is_free);
        let connectable = has_room && (self.is_reachable || self.accepts_pairing);
        let visible = has_room && self.accepts_pairing;
        self.out.command(hci::WRITE_SCAN_ENABLE, &[u8::from(connectable) << 1 | u8::from(visible)]);
    }

    /// Calls a known phone. The answer is `Event::Connected` or `Notice::Unreachable`.
    pub fn connect(&mut self, address: Address) -> bool {
        if !self.is_ready || self.links.iter().any(|link| link.address == address) {
            return false;
        }
        let Some(link) = self.links.iter_mut().find(|link| link.is_free()) else { return false };
        link.begin(address, true);
        // Every packet type, enhanced data rate included: its bits forbid.
        const ALL_PACKETS: [u8; 2] = [0x18, 0xCC];
        const SCANS_OFTEN: u8 = 1;
        const ALLOW_ROLE_SWITCH: u8 = 1;
        let [a, b] = ALL_PACKETS;
        self.out.with_address(hci::CREATE_CONNECTION, address, &[a, b, SCANS_OFTEN, 0, 0, 0, ALLOW_ROLE_SWITCH]);
        true
    }

    pub fn disconnect(&mut self, link: LinkId) {
        if let Some(handle) = self.links.get(usize::from(link.0)).and_then(|link| link.handle) {
            self.out.with_handle(hci::DISCONNECT, handle, &[error::REMOTE_USER_ENDED]);
        }
    }

    pub fn is_connected(&self, address: Address) -> bool {
        self.links.iter().any(|link| link.address == address && link.handle.is_some())
    }

    /// A call is under way: the radio makes one at a time.
    pub fn is_calling(&self) -> bool {
        self.links.iter().any(|link| link.outgoing && link.handle.is_none())
    }

    pub fn press(&mut self, link: LinkId, button: Button) {
        self.with(link, Service::Remote, |link, output| {
            link.remote.press(button, output);
            true
        });
    }

    /// The answers are `Event::Track` and `Event::Position`.
    pub fn ask_track(&mut self, link: LinkId) {
        self.with(link, Service::Remote, |link, output| {
            link.remote.ask_track(output);
            true
        });
    }

    /// Tells the phone the volume of the box, from 0 to 127.
    pub fn set_volume(&mut self, link: LinkId, volume: u8) {
        self.with(link, Service::Remote, |link, output| {
            link.remote.set_volume(volume, output);
            true
        });
    }

    /// Sends everything, or nothing and returns false.
    pub fn send_serial(&mut self, link: LinkId, bytes: &[u8]) -> bool {
        self.with(link, Service::Serial, |link, output| link.serial.send(bytes, output))
    }

    #[cfg(feature = "calls")]
    pub fn ask(&mut self, link: LinkId, request: Request) -> bool {
        self.with(link, Service::Serial, |link, output| link.serial.ask(request, output))
    }

    /// The handle of the voice link, for the packets of the microphone.
    #[cfg(feature = "calls")]
    pub fn voice(&self) -> Option<u16> {
        self.voice.map(|(handle, _)| handle)
    }

    /// Sends one packet to the home, or nothing and returns false.
    pub fn send_home(&mut self, link: LinkId, bytes: &[u8]) -> bool {
        self.with(link, Service::Home, |_, output| output.send(&[bytes]))
    }

    fn with(&mut self, link: LinkId, service: Service, act: impl FnOnce(&mut Link, &mut Output<'_>) -> bool) -> bool {
        let Some(link) = self.links.get_mut(usize::from(link.0)) else { return false };
        let (Some(handle), Some(route)) = (link.handle, link.channels.route(service)) else { return false };
        act(link, &mut self.out.to(handle, route))
    }

    /// Gives the next packet for the radio, if there is one: its kind, then its bytes.
    /// To call until it returns false.
    pub fn transmit(&mut self, mut send: impl FnMut(u8)) -> bool {
        if self.waiting.is_none()
            && let Some(code) = self.out.commands.front()
        {
            self.waiting = Some((code, self.now));
            send(hci::COMMAND);
            self.out.commands.pop(send);
            return true;
        }
        while self.out.room > 0
            && let Some(header) = self.out.packets.front()
        {
            // The link may have ended while the packet waited.
            let Some(link) = self.links.iter_mut().find(|link| link.handle == Some(header & 0xFFF)) else {
                self.out.packets.pop(|_| {});
                continue;
            };
            link.in_flight += 1;
            self.out.room -= 1;
            send(hci::ACL);
            self.out.packets.pop(send);
            return true;
        }
        false
    }

    /// To call regularly, with a clock in milliseconds.
    #[inline(never)]
    pub fn tick(&mut self, now: u32, app: &mut impl App) {
        self.now = now;
        if let Some((_, since)) = self.waiting
            && now.wrapping_sub(since) > COMMAND_TIMEOUT
            && !self.is_lost
        {
            self.is_lost = true;
            app.notice(Notice::Lost);
        }
        for link in &mut self.links {
            if let (Some(handle), Some(due)) = (link.handle, link.remote_due)
                && now.wrapping_sub(due) < u32::MAX / 2
            {
                link.remote_due = None;
                if !link.channels.has(Service::Remote) {
                    link.channels.open(Service::Remote, &mut self.out.to(handle, SIGNALLING));
                }
            }
        }
    }

    /// Takes one packet from the radio.
    pub fn receive(&mut self, kind: u8, packet: &[u8], app: &mut impl App) {
        match kind {
            hci::EVENT => {
                let mut reader = Reader(packet);
                if let (Some(event), Some(_length)) = (reader.u8(), reader.u8()) {
                    self.radio(event, reader, app);
                }
            }
            hci::ACL => {
                self.data(Reader(packet), app);
            }
            #[cfg(feature = "calls")]
            hci::VOICE => {
                let mut reader = Reader(packet);
                if let (Some(header), Some(_length), Some((handle, link))) = (reader.le16(), reader.u8(), self.voice)
                    && header & 0xFFF == handle
                {
                    app.event(link, Event::Voice(reader.0));
                }
            }
            _ => {}
        }
    }

    /// Not inlined, as `join`: a new link takes a kilobyte of the stack.
    #[inline(never)]
    fn radio(&mut self, event: u8, mut reader: Reader<'_>, app: &mut impl App) -> Option<()> {
        match event {
            event::COMMAND_COMPLETE => {
                let _allowed = reader.u8()?;
                let opcode = reader.le16()?;
                self.answered(opcode, reader, app);
            }
            event::COMMAND_STATUS => {
                let (status, _allowed, opcode) = (reader.u8()?, reader.u8()?, reader.le16()?);
                self.answered(opcode, Reader(&[]), app);
                if status != 0 && opcode == hci::CREATE_CONNECTION {
                    self.give_up_calls(app);
                }
            }
            event::CONNECTION_REQUEST => {
                let address = Address(reader.array()?);
                let _class = reader.take(3)?;
                self.called(address, reader.u8()?, app);
            }
            event::CONNECTED => {
                let (status, handle, address) = (reader.u8()?, reader.le16()?, Address(reader.array()?));
                self.connected(status, handle, address, app);
            }
            event::DISCONNECTED => {
                let (_status, handle) = (reader.u8()?, reader.le16()?);
                self.disconnected(handle, app);
            }
            #[cfg(feature = "calls")]
            event::VOICE_CONNECTED => {
                let (status, handle, address) = (reader.u8()?, reader.le16()?, Address(reader.array()?));
                let i = self.links.iter().position(|link| link.address == address)?;
                if status == 0 {
                    self.voice = Some((handle, LinkId(i as u8)));
                    app.event(LinkId(i as u8), Event::VoiceStarted);
                }
            }
            event::PACKETS_COMPLETED => {
                for _ in 0..reader.u8()? {
                    let (handle, count) = (reader.le16()?, reader.le16()?);
                    if let Some(link) = self.links.iter_mut().find(|link| link.handle == Some(handle)) {
                        let done = link.in_flight.min(u8::try_from(count).unwrap_or(u8::MAX));
                        link.in_flight -= done;
                        self.out.room += done;
                    }
                }
            }
            event::LINK_KEY_REQUEST => {
                let address = Address(reader.array()?);
                match app.key(address) {
                    Some(key) => self.out.with_address(hci::LINK_KEY_REPLY, address, &key.0),
                    None => self.out.with_address(hci::NO_LINK_KEY_REPLY, address, &[]),
                }
            }
            event::IO_CAPABILITY_REQUEST => {
                let address = Address(reader.array()?);
                if self.accepts_pairing {
                    // No screen, no keyboard; kept for next time, without a code to compare.
                    const NO_INPUT_NO_OUTPUT: u8 = 3;
                    const GENERAL_BONDING: u8 = 4;
                    let answer = [NO_INPUT_NO_OUTPUT, 0, GENERAL_BONDING];
                    self.out.with_address(hci::IO_CAPABILITY_REPLY, address, &answer);
                } else {
                    self.out.with_address(hci::NO_IO_CAPABILITY_REPLY, address, &[error::PAIRING_NOT_ALLOWED]);
                }
            }
            event::CONFIRMATION_REQUEST => {
                let address = Address(reader.array()?);
                let answer = if self.accepts_pairing { hci::CONFIRM } else { hci::DO_NOT_CONFIRM };
                self.out.with_address(answer, address, &[]);
            }
            event::PIN_REQUEST => self.out.with_address(hci::NO_PIN_REPLY, Address(reader.array()?), &[]),
            event::PASSKEY_REQUEST => self.out.with_address(hci::NO_PASSKEY_REPLY, Address(reader.array()?), &[]),
            event::LINK_KEY => {
                let (address, key) = (Address(reader.array()?), LinkKey(reader.array()?));
                let i = self.links.iter().position(|link| link.address == address)?;
                app.event(LinkId(i as u8), Event::Paired { address, key });
            }
            event::AUTHENTICATED => {
                let (status, handle) = (reader.u8()?, reader.le16()?);
                let link = self.links.iter_mut().find(|link| link.handle == Some(handle))?;
                link.authenticating = false;
                if status == 0 {
                    self.out.with_handle(hci::ENCRYPT, handle, &[1]);
                } else {
                    self.out.with_handle(hci::DISCONNECT, handle, &[error::AUTHENTICATION_FAILURE]);
                }
            }
            event::ENCRYPTION => {
                let (status, handle, enabled) = (reader.u8()?, reader.le16()?, reader.u8()?);
                let link = self.links.iter_mut().find(|link| link.handle == Some(handle))?;
                if status == 0 && enabled != 0 {
                    self.out.with_handle(hci::READ_KEY_SIZE, handle, &[]);
                } else {
                    link.encrypted = false;
                    self.out.with_handle(hci::DISCONNECT, handle, &[error::AUTHENTICATION_FAILURE]);
                }
            }
            event::HARDWARE_ERROR if !self.is_lost => {
                self.is_lost = true;
                app.notice(Notice::Lost);
            }
            _ => {}
        }
        Some(())
    }

    fn answered(&mut self, opcode: u16, mut reader: Reader<'_>, app: &mut impl App) -> Option<()> {
        if self.waiting.is_some_and(|(waiting, _)| waiting == opcode) {
            self.waiting = None;
        }
        let status = reader.u8();
        if status == Some(0) {
            match opcode {
                hci::READ_VERSION => self.version = reader.u8()?,
                hci::READ_ADDRESS => self.address = Address(reader.array()?),
                hci::READ_BUFFER_SIZE => {
                    let (length, _voice, packets) = (reader.le16()?, reader.u8()?, reader.le16()?);
                    self.out.fragment = usize::from(length).clamp(27, MTU + 4);
                    self.out.room = u8::try_from(packets).unwrap_or(u8::MAX);
                }
                hci::READ_EXTENDED_FEATURES => {
                    let (_page, _last, features) = (reader.u8()?, reader.u8()?, reader.array::<8>()?);
                    const SECURE_CONNECTIONS: u8 = 1;
                    if features[1] & SECURE_CONNECTIONS != 0 {
                        self.out.command(hci::WRITE_SECURE_CONNECTIONS, &[1]);
                    }
                }
                hci::READ_KEY_SIZE => {
                    let (handle, size) = (reader.le16()?, reader.u8()?);
                    self.encrypted(handle, size, app);
                }
                _ => {}
            }
        }
        if opcode == hci::WRITE_INQUIRY_RESPONSE && !self.is_ready {
            self.is_ready = true;
            self.write_scan();
            app.notice(Notice::Ready { address: self.address, version: self.version });
        }
        Some(())
    }

    /// Someone calls the box.
    fn called(&mut self, address: Address, kind: u8, app: &mut impl App) {
        #[cfg(feature = "calls")]
        if kind != hci::DATA_LINK
            && self.voice.is_none()
            && self.links.iter().any(|link| link.address == address && link.encrypted && link.serial.has_calls())
        {
            // 8000 bytes each second both ways, any delay, 16 bits for us and CVSD in the air,
            // any packet, sent again as the radio likes: what the original asks for.
            const TERMS: [u8; 15] = [0x40, 0x1F, 0, 0, 0x40, 0x1F, 0, 0, 0xFF, 0xFF, 0x60, 0x00, 0xFF, 0x3F, 0x00];
            self.out.with_address(hci::ACCEPT_VOICE, address, &TERMS);
            return;
        }
        if kind != hci::DATA_LINK {
            // The microphone would start here.
            self.out.with_address(hci::REJECT_VOICE, address, &[error::LIMITED_RESOURCES]);
            return;
        }
        let is_welcome = self.accepts_pairing || self.is_reachable && app.key(address).is_some();
        let others = self.links.iter().any(|link| !link.is_free());
        let free = self.links.iter_mut().find(|link| link.is_free());
        match (is_welcome, free) {
            (true, Some(link)) => {
                link.begin(address, false);
                // Between two links the box does best as the one that sets the pace.
                let role = u8::from(!others);
                self.out.with_address(hci::ACCEPT_CONNECTION, address, &[role]);
            }
            (true, None) => self.out.with_address(hci::REJECT_CONNECTION, address, &[error::LIMITED_RESOURCES]),
            (false, _) => self.out.with_address(hci::REJECT_CONNECTION, address, &[error::UNACCEPTABLE_ADDRESS]),
        }
    }

    fn connected(&mut self, status: u8, handle: u16, address: Address, app: &mut impl App) -> Option<()> {
        let i = self.links.iter().position(|link| link.address == address && link.handle.is_none())?;
        let link = &mut self.links[i];
        if status != 0 {
            let outgoing = link.outgoing;
            *link = Link::new();
            if outgoing {
                app.notice(Notice::Unreachable(address));
            }
            return Some(());
        }
        link.handle = Some(handle);
        if link.outgoing {
            link.authenticating = true;
            self.out.with_handle(hci::AUTHENTICATE, handle, &[]);
        }
        self.write_scan();
        app.event(LinkId(i as u8), Event::Connected(address));
        Some(())
    }

    /// The radio refused a call before making it.
    fn give_up_calls(&mut self, app: &mut impl App) {
        for link in &mut self.links {
            if link.outgoing && link.handle.is_none() && !link.is_free() {
                let address = link.address;
                *link = Link::new();
                app.notice(Notice::Unreachable(address));
            }
        }
    }

    fn encrypted(&mut self, handle: u16, key_size: u8, app: &mut impl App) -> Option<()> {
        let i = self.links.iter().position(|link| link.handle == Some(handle))?;
        let link = &mut self.links[i];
        // An attacker can talk two devices into a key short enough to be guessed (KNOB).
        const SHORTEST_KEY: u8 = 7;
        if key_size < SHORTEST_KEY {
            self.out.with_handle(hci::DISCONNECT, handle, &[error::AUTHENTICATION_FAILURE]);
            return Some(());
        }
        if !core::mem::replace(&mut link.encrypted, true) {
            app.event(LinkId(i as u8), Event::Secured);
        }
        let mut output = self.out.to(handle, SIGNALLING);
        link.channels.encrypted(&mut output);
        if link.outgoing && !link.channels.has(Service::Stream) {
            // The phone then does the rest, as when it calls by itself.
            link.channels.open(Service::Stream, &mut output);
        }
        Some(())
    }

    fn disconnected(&mut self, handle: u16, app: &mut impl App) -> Option<()> {
        #[cfg(feature = "calls")]
        if let Some((voice, link)) = self.voice
            && (voice == handle || self.links[usize::from(link.0)].handle == Some(handle))
        {
            self.voice = None;
            app.event(link, Event::VoiceStopped);
        }
        let i = self.links.iter().position(|link| link.handle == Some(handle))?;
        let id = LinkId(i as u8);
        let link = &mut self.links[i];
        self.out.room += link.in_flight;
        let mut notify = |event: Event<'_>| app.event(id, event);
        link.sink.closed(&mut notify);
        link.serial.closed(&mut notify);
        if link.channels.route(Service::Home).is_some() {
            notify(Event::HomeClosed);
        }
        notify(Event::Disconnected(link.address));
        *link = Link::new();
        self.write_scan();
        Some(())
    }

    fn data(&mut self, mut reader: Reader<'_>, app: &mut impl App) -> Option<()> {
        const CONTINUES: u16 = 0b01;
        let (header, _length) = (reader.le16()?, reader.le16()?);
        let i = self.links.iter().position(|link| link.handle == Some(header & 0xFFF))?;
        let piece = reader.0;
        let link = &mut self.links[i];
        if header >> 12 & 0b11 == CONTINUES {
            if link.received_length == 0 {
                return None;
            }
        } else {
            link.received_length = 0;
            if whole_length(piece) == Some(piece.len()) {
                self.packet(i, piece, app);
                return Some(());
            }
        }
        self.join(i, piece, app)
    }

    /// Puts the pieces of a packet back together. Not inlined: the caller would keep room
    /// for a whole packet on its stack.
    #[inline(never)]
    fn join(&mut self, i: usize, piece: &[u8], app: &mut impl App) -> Option<()> {
        let link = &mut self.links[i];
        let end = link.received_length + piece.len();
        let Some(room) = link.received.get_mut(link.received_length..end) else {
            link.received_length = 0;
            return None;
        };
        room.copy_from_slice(piece);
        link.received_length = end;
        if whole_length(&link.received[..end]).is_some_and(|whole| whole <= end) {
            let received = core::mem::replace(&mut link.received, [0; MTU + 4]);
            link.received_length = 0;
            self.packet(i, &received[..end], app);
        }
        Some(())
    }

    fn packet(&mut self, i: usize, packet: &[u8], app: &mut impl App) -> Option<()> {
        let mut reader = Reader(packet);
        let (_length, number) = (reader.le16()?, reader.le16()?);
        let body = reader.0;
        let link = &mut self.links[i];
        let handle = link.handle?;
        let id = LinkId(i as u8);

        if number == SIGNALLING.0 {
            let mut changes = [const { None }; 4];
            let mut count = 0;
            let accepts_music = link.sink.accepts_transport();
            let mut output = self.out.to(handle, SIGNALLING);
            link.channels.receive(body, link.encrypted, accepts_music, &mut output, &mut |change| {
                if let Some(slot) = changes.get_mut(count) {
                    *slot = Some(change);
                    count += 1;
                }
            });
            for change in changes.into_iter().flatten() {
                self.changed(i, change, app);
            }
            return Some(());
        }

        let service = link.channels.service(number)?;
        let route = link.channels.route(service)?;
        let mut output = self.out.to(handle, route);
        let mut notify = |event: Event<'_>| app.event(id, event);
        match service {
            Service::Directory => sdp::receive(body, route.1.into(), &mut output),
            Service::Serial => link.serial.receive(body, &mut output, &mut notify),
            Service::Remote => link.remote.receive(body, &mut output, &mut notify),
            Service::Stream => {
                let Settings { endpoints, delay, .. } = self.settings;
                link.sink.receive(body, endpoints, delay, &mut output, &mut notify);
            }
            Service::Music => {
                if link.sink.is_streaming()
                    && let Some(media) = avdtp::media(body)
                {
                    notify(Event::Media(media));
                }
            }
            Service::Home => notify(Event::Home(body)),
        }
        Some(())
    }

    fn changed(&mut self, i: usize, change: Change, app: &mut impl App) -> Option<()> {
        let id = LinkId(i as u8);
        let link = &mut self.links[i];
        let handle = link.handle?;
        let mut notify = |event: Event<'_>| app.event(id, event);
        match change {
            Change::NeedsEncryption => {
                if !core::mem::replace(&mut link.authenticating, true) {
                    self.out.with_handle(hci::AUTHENTICATE, handle, &[]);
                }
            }
            Change::Opened(Service::Remote) => {
                let route = link.channels.route(Service::Remote)?;
                link.remote.opened(&mut self.out.to(handle, route));
            }
            Change::Opened(Service::Stream) => link.remote_due = Some(self.now.wrapping_add(REMOTE_DELAY)),
            Change::Opened(Service::Home) => notify(Event::HomeOpened),
            Change::Opened(_) => {}
            Change::Closed(Service::Remote) => link.remote.closed(),
            Change::Closed(Service::Stream | Service::Music) => link.sink.closed(&mut notify),
            Change::Closed(Service::Serial) => link.serial.closed(&mut notify),
            Change::Closed(Service::Home) => notify(Event::HomeClosed),
            Change::Closed(Service::Directory) => {}
        }
        Some(())
    }
}

fn whole_length(packet: &[u8]) -> Option<usize> {
    Reader(packet).le16().map(|length| usize::from(length) + 4)
}
