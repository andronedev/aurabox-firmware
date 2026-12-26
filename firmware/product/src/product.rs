//! The behaviour of the box. It is told what happens and answers with actions, so
//! that all of it runs in tests.

use bluetooth::avrcp::Button;
use bluetooth::host::{LINKS, Notice};
use bluetooth::{Address, Event, LinkId, LinkKey};
use display::{Canvas, Color, SIZE};
use sensors::{BUTTONS, Debounce, Key, battery_level};

use crate::control::{self, Command, Deframer, Message, Time, View, code};
use crate::kept::Settings;
use crate::phones::Phones;
use crate::press::{Press, Presses};
use crate::scenes::{self, Levels, Scenery};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    On,
    /// Dark and silent, but the radio listens: this is "off" for the home.
    Standby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Who may connect: known phones, new ones.
    OpenTo { known: bool, new: bool },
    Connect(Address),
    Disconnect(LinkId),
    Press(LinkId, Button),
    TellVolume(LinkId, u8),
    SendSerial(LinkId, Message),
    SendHome(LinkId, Message),
    Tune(u8, [i32; 5]),
    /// The known phones changed: to be kept for the next start.
    Save,
}

const ACTIONS: usize = 24;

/// Volumes go from 0 to 127, as phones count them.
pub const FULL_VOLUME: u8 = 127;
const VOLUME_STEP: u8 = 8;
/// The original application counts from 0 to 16.
const APPLICATION_STEPS: u32 = 16;

/// A kept volume never starts louder than this.
const LOUDEST_START: u8 = 64;

/// On battery only: a standby this long ends in a real power off, which spares it.
const STANDBY_TIME: u32 = 15 * 60_000;
/// Under this for ten measures in a row the battery is empty, as the original has it.
const EMPTY_MV: u32 = 3_500;
const EMPTY_MEASURES: u8 = 10;

const PAIRING_TIME: u32 = 180_000;
const NOTICE_TIME: u32 = 1_500;
/// A phone that has just been called and did not answer is not called again before this.
const CALL_PAUSE: u32 = 2_000;

/// Pictures sent one after the other by the original application.
const FRAMES: usize = 12;
/// Plus and light together, in the order of `BUTTONS`.
const SOUND_BUTTONS: u8 = 0b11000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    Volume,
    Battery,
    Paired,
    Sound,
}

#[derive(Clone, Copy, Default)]
struct Peer {
    address: Option<Address>,
    is_home: bool,
    is_streaming: bool,
    is_playing: bool,
}

struct Pictures {
    frames: [Option<Canvas>; FRAMES],
    delay: u32,
    since: u32,
}

impl Pictures {
    const fn new() -> Self {
        Self { frames: [const { None }; FRAMES], delay: 1, since: 0 }
    }

    fn is_shown(&self) -> bool {
        self.frames.iter().any(Option::is_some)
    }

    /// In place: they take a large part of the stack.
    fn clear(&mut self) {
        self.frames.fill(None);
    }

    fn now(&self, now: u32) -> Option<Canvas> {
        let count = self.frames.iter().take_while(|frame| frame.is_some()).count().max(1);
        let step = now.wrapping_sub(self.since) / self.delay;
        self.frames[step as usize % count].clone()
    }
}

pub struct Product {
    power: Power,
    now: u32,
    volume: u8,
    /// 0 is the normal sound, 1 the bass boost, 2 the one that the home tunes.
    sound: u8,
    is_changing_sound: bool,
    view: View,
    /// Pictures drawn by the application or the home, shown instead of the view.
    pictures: Pictures,
    lamp: Color,
    brightness: u8,
    overlay: Option<(Overlay, u32)>,
    pairing_until: Option<u32>,
    phones: Phones,
    peers: [Peer; LINKS],
    /// The link that is heard.
    source: Option<LinkId>,
    /// The next known phone to call, and when.
    call: Option<(usize, u32)>,
    time: Option<(Time, u32)>,
    celsius: Option<i32>,
    battery: u32,
    is_plugged: bool,
    empty_measures: u8,
    standby_since: u32,
    debounce: Debounce,
    presses: Presses<{ BUTTONS.len() }>,
    deframers: [Deframer; LINKS],
    actions: [Option<Action>; ACTIONS],
    first_action: usize,
    action_count: usize,
}

impl Default for Product {
    fn default() -> Self {
        Self::new()
    }
}

impl Product {
    pub const fn new() -> Self {
        Self {
            power: Power::On,
            now: 0,
            volume: 48,
            sound: 0,
            is_changing_sound: false,
            view: View::Clock,
            pictures: Pictures::new(),
            lamp: Color::White,
            brightness: 7,
            overlay: None,
            pairing_until: None,
            phones: Phones::new(),
            peers: [Peer { address: None, is_home: false, is_streaming: false, is_playing: false }; LINKS],
            source: None,
            call: None,
            time: None,
            celsius: None,
            battery: 0,
            is_plugged: true,
            empty_measures: 0,
            standby_since: 0,
            debounce: Debounce::new(),
            presses: Presses::new(),
            deframers: [const { Deframer::new() }; LINKS],
            actions: [None; ACTIONS],
            first_action: 0,
            action_count: 0,
        }
    }

    pub fn power(&self) -> Power {
        self.power
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }

    pub fn sound(&self) -> u8 {
        self.sound
    }

    /// The link whose music is to be played, if any.
    pub fn source(&self) -> Option<LinkId> {
        self.source
    }

    pub fn phones(&self) -> &Phones {
        &self.phones
    }

    /// The phones kept from last time, before the radio starts.
    pub fn set_phones(&mut self, phones: Phones) {
        self.phones = phones;
    }

    pub fn settings(&self) -> Settings {
        let Self { volume, view, brightness, lamp, .. } = *self;
        // The sound that the home tunes is not kept: its filters are not.
        Settings { volume, sound: u8::from(self.sound == 1), view, brightness, lamp }
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.volume = settings.volume.min(LOUDEST_START);
        self.sound = settings.sound.min(1);
        self.view = settings.view;
        self.brightness = settings.brightness.clamp(1, 7);
        self.lamp = settings.lamp;
    }

    /// Whether the power has to go off for good, to spare the battery.
    pub fn is_worn_out(&self) -> bool {
        let is_forgotten =
            self.power == Power::Standby && self.now.wrapping_sub(self.standby_since) > STANDBY_TIME;
        !self.is_plugged && (is_forgotten || self.empty_measures >= EMPTY_MEASURES)
    }

    pub fn is_pairing(&self) -> bool {
        self.power == Power::On && (self.pairing_until.is_some() || self.phones.is_empty())
    }

    /// The next thing to do, in the order decided.
    pub fn next_action(&mut self) -> Option<Action> {
        if self.action_count == 0 {
            return None;
        }
        let action = self.actions[self.first_action].take();
        self.first_action = (self.first_action + 1) % ACTIONS;
        self.action_count -= 1;
        action
    }

    fn act(&mut self, action: Action) {
        if self.action_count < ACTIONS {
            self.actions[(self.first_action + self.action_count) % ACTIONS] = Some(action);
            self.action_count += 1;
        }
    }

    fn open(&mut self) {
        self.act(Action::OpenTo { known: true, new: self.is_pairing() });
    }

    fn show(&mut self, overlay: Overlay) {
        self.overlay = Some((overlay, self.now.wrapping_add(NOTICE_TIME)));
    }

    // Power.

    pub fn set_power(&mut self, power: Power) {
        if power == self.power {
            return;
        }
        self.power = power;
        self.overlay = None;
        self.pairing_until = None;
        self.call = None;
        match power {
            Power::On => self.call_phones(),
            Power::Standby => {
                self.standby_since = self.now;
                for i in 0..LINKS {
                    let peer = self.peers[i];
                    let link = LinkId(i as u8);
                    if peer.is_streaming {
                        self.act(Action::Press(link, Button::Pause));
                    }
                    // The home stays: it is what switches the box on again.
                    if peer.address.is_some() && !peer.is_home {
                        self.act(Action::Disconnect(link));
                    }
                }
                self.source = None;
            }
        }
        self.open();
    }

    /// Calls the known phones, the last used first, until one answers.
    fn call_phones(&mut self) {
        if !self.phones.is_empty() {
            self.call = Some((0, self.now));
        }
    }

    // What comes from outside.

    /// `raw` holds one bit per button, bounces included. To call every 10 ms.
    pub fn buttons(&mut self, raw: u8) {
        self.debounce.update(raw);
        if !self.debounce.is_settled() {
            return;
        }
        let held = self.debounce.held();
        let was_changing = core::mem::replace(&mut self.is_changing_sound, held == SOUND_BUTTONS);
        if self.is_changing_sound && !was_changing {
            self.sound = u8::from(self.sound == 0);
            self.show(Overlay::Sound);
        }
        let Some((i, press)) = self.presses.update(held, self.now) else { return };
        let key = BUTTONS[i].key;
        if self.power == Power::Standby {
            self.set_power(Power::On);
            return;
        }
        match (key, press) {
            (Key::Power, Press::Short) => self.show(Overlay::Battery),
            (Key::Power, Press::Long) => self.set_power(Power::Standby),
            (Key::Play, Press::Short) => self.play_pause(),
            // Drops the phone and lets another one in.
            (Key::Play, Press::Long) => self.set_pairing(!self.is_pairing()),
            (Key::Minus, Press::Short) => self.step_volume(-1),
            (Key::Plus, Press::Short) => self.step_volume(1),
            (Key::Minus, Press::Long) => self.press(Button::Previous),
            (Key::Plus, Press::Long) => self.press(Button::Next),
            (Key::Light, Press::Short) => self.next_view(),
            (Key::Light, Press::Long) => {
                self.brightness = if self.brightness > 1 { 1 } else { 7 };
            }
        }
    }

    pub fn sensors(&mut self, celsius: i32, battery_mv: u32, is_plugged: bool) {
        self.celsius = Some(celsius);
        self.battery = battery_level(battery_mv);
        if self.is_plugged != is_plugged {
            self.standby_since = self.now;
        }
        self.is_plugged = is_plugged;
        let is_empty = !is_plugged && battery_mv < EMPTY_MV;
        self.empty_measures = if is_empty { self.empty_measures.saturating_add(1) } else { 0 };
    }

    pub fn key(&self, address: Address) -> Option<LinkKey> {
        self.phones.key(address)
    }

    pub fn notice(&mut self, notice: Notice) {
        match notice {
            Notice::Ready { .. } => {
                self.peers = [Peer::default(); LINKS];
                self.source = None;
                self.open();
                if self.power == Power::On {
                    self.call_phones();
                }
            }
            Notice::Unreachable(_) => {
                if let Some((rank, _)) = self.call {
                    let next = rank + 1;
                    self.call = self.phones.get(next).map(|_| (next, self.now.wrapping_add(CALL_PAUSE)));
                }
            }
            Notice::Lost => {}
        }
    }

    pub fn event(&mut self, link: LinkId, event: Event<'_>) {
        let i = usize::from(link.0);
        let Some(peer) = self.peers.get_mut(i) else { return };
        match event {
            Event::Connected(address) => {
                *peer = Peer { address: Some(address), ..Peer::default() };
                self.deframers[i] = Deframer::new();
                self.call = None;
            }
            Event::Disconnected(_) => {
                *peer = Peer::default();
                self.stopped(link);
            }
            Event::Paired { address, key } => {
                self.phones.remember(address, key);
                self.pairing_until = None;
                self.act(Action::Save);
                self.open();
                self.show(Overlay::Paired);
            }
            Event::Secured => {
                if let Some(address) = peer.address {
                    self.phones.used(address);
                }
            }
            Event::StreamStarted => {
                peer.is_streaming = true;
                self.started(link);
            }
            Event::StreamSuspended | Event::StreamClosed => {
                peer.is_streaming = false;
                self.stopped(link);
            }
            Event::Playing(is_playing) => peer.is_playing = is_playing,
            Event::Volume(volume) => {
                self.volume = volume.min(FULL_VOLUME);
                if self.power == Power::On {
                    self.show(Overlay::Volume);
                }
            }
            Event::VolumeStep(step) => self.step_volume(step),
            Event::Serial(bytes) => {
                for byte in bytes {
                    let mut body = [0; 96];
                    if let Some(command) = self.deframers[i].push(*byte) {
                        let length = command.len();
                        body[..length].copy_from_slice(command);
                        let answer = self.obey(link, &body[..length]);
                        self.act(Action::SendSerial(link, answer.framed()));
                    }
                }
            }
            Event::HomeOpened => peer.is_home = true,
            Event::HomeClosed => peer.is_home = false,
            Event::Home(body) => {
                let answer = self.obey(link, body);
                self.act(Action::SendHome(link, answer));
            }
            Event::StreamConfigured(_)
            | Event::Media(_)
            | Event::Track { .. }
            | Event::SerialOpened
            | Event::SerialClosed => {}
        }
    }

    /// The last to start is the one heard; music also wakes the box up.
    fn started(&mut self, link: LinkId) {
        if let Some(other) = self.source.replace(link)
            && other != link
        {
            self.act(Action::Press(other, Button::Pause));
        }
        if self.power == Power::Standby {
            self.set_power(Power::On);
            self.call = None;
        }
    }

    fn stopped(&mut self, link: LinkId) {
        if self.source == Some(link) {
            self.source =
                self.peers.iter().position(|peer| peer.is_streaming).map(|i| LinkId(i as u8));
        }
    }

    /// Executes a command and returns its answer.
    fn obey(&mut self, link: LinkId, body: &[u8]) -> Message {
        let Some(name) = body.first().copied() else { return control::refused(0) };
        let Some(command) = Command::read(body) else { return control::refused(name) };
        let mut values = [0; 10];
        let mut length = 0;
        let mut answer = |bytes: &[u8]| {
            values[..bytes.len()].copy_from_slice(bytes);
            length = bytes.len();
        };
        match command {
            Command::SetVolume(level) => {
                let level = u32::from(level).min(APPLICATION_STEPS);
                self.set_volume((level * u32::from(FULL_VOLUME) / APPLICATION_STEPS) as u8);
            }
            Command::GetVolume => answer(&[self.application_volume()]),
            Command::GetPlaying => answer(&[u8::from(self.source.is_some())]),
            Command::SetTime(time) => self.time = Some((time, self.now)),
            Command::SetBrightness(level) => self.brightness = (u32::from(level) * 8 / 211).min(7) as u8,
            Command::Show(picture) => self.show_picture(0, 0, picture),
            Command::ShowFrame { index, delay, picture } => self.show_picture(index, delay, picture),
            Command::SetView(view) => {
                self.view = view;
                self.pictures.clear();
            }
            Command::GetView => {
                const PICTURES: u8 = 0x0A;
                let view = View::ALL.iter().position(|view| *view == self.view).unwrap_or(0) as u8;
                answer(&[if self.pictures.is_shown() { PICTURES } else { view }]);
            }
            Command::SetLamp(color) => {
                self.lamp = color;
                self.view = View::Lamp;
                self.pictures.clear();
            }
            Command::SetPower(on) => self.set_power(if on { Power::On } else { Power::Standby }),
            Command::GetState => answer(&self.state()),
            Command::SetPairing(on) => self.set_pairing(on),
            Command::PlayPause => self.play_pause(),
            Command::Next => self.press(Button::Next),
            Command::Previous => self.press(Button::Previous),
            Command::SetSound(sound) => {
                self.sound = sound;
                self.show(Overlay::Sound);
            }
            Command::Tune(place, values) => self.act(Action::Tune(place, values)),
        }
        if name >= code::SET_POWER
            && let Some(peer) = self.peers.get_mut(usize::from(link.0))
        {
            // Only the home speaks these.
            peer.is_home = true;
        }
        control::accepted(name, &values[..length])
    }

    fn state(&self) -> [u8; 10] {
        const FORMAT: u8 = 1;
        let celsius = self.celsius.unwrap_or(i32::from(i8::MIN)).clamp(i8::MIN.into(), i8::MAX.into()) as i8;
        [
            FORMAT,
            u8::from(self.power == Power::On),
            self.volume,
            u8::from(self.source.is_some()),
            View::ALL.iter().position(|view| *view == self.view).unwrap_or(0) as u8,
            self.battery as u8,
            u8::from(self.is_plugged),
            celsius.to_le_bytes()[0],
            self.peers.iter().filter(|peer| peer.address.is_some()).count() as u8,
            u8::from(self.is_pairing()),
        ]
    }

    // Playing.

    fn application_volume(&self) -> u8 {
        (u32::from(self.volume) * APPLICATION_STEPS).div_ceil(u32::from(FULL_VOLUME)) as u8
    }

    fn step_volume(&mut self, step: i8) {
        let volume = i32::from(self.volume) + i32::from(step) * i32::from(VOLUME_STEP);
        self.set_volume(volume.clamp(0, FULL_VOLUME.into()) as u8);
    }

    fn set_volume(&mut self, volume: u8) {
        self.volume = volume;
        for i in 0..LINKS {
            if self.peers[i].address.is_some() {
                self.act(Action::TellVolume(LinkId(i as u8), volume));
            }
        }
        if self.power == Power::On {
            self.show(Overlay::Volume);
        }
    }

    /// The link that music buttons are for.
    fn player(&self) -> Option<LinkId> {
        let phone = |peer: &Peer| peer.address.is_some() && !peer.is_home;
        self.source.or_else(|| self.peers.iter().position(phone).map(|i| LinkId(i as u8)))
    }

    fn press(&mut self, button: Button) {
        if let Some(link) = self.player() {
            self.act(Action::Press(link, button));
        }
    }

    fn play_pause(&mut self) {
        match self.player() {
            Some(link) => {
                let peer = self.peers[usize::from(link.0)];
                let button = if peer.is_playing || peer.is_streaming { Button::Pause } else { Button::Play };
                self.act(Action::Press(link, button));
            }
            None => self.call_phones(),
        }
    }

    pub fn set_pairing(&mut self, on: bool) {
        if on && self.power == Power::Standby {
            self.set_power(Power::On);
        }
        self.pairing_until = on.then_some(self.now.wrapping_add(PAIRING_TIME));
        if on {
            self.call = None;
            let is_full = self.peers.iter().all(|peer| peer.address.is_some());
            let phone = self.peers.iter().position(|peer| !peer.is_home);
            if let (true, Some(i)) = (is_full, phone) {
                self.act(Action::Disconnect(LinkId(i as u8)));
            }
        }
        self.open();
    }

    // The screen.

    fn next_view(&mut self) {
        const CYCLE: [View; 6] =
            [View::Clock, View::Temperature, View::Music, View::Rainbow, View::Party, View::Lamp];
        let was_picture = self.pictures.is_shown();
        self.pictures.clear();
        let i = CYCLE.iter().position(|view| *view == self.view).unwrap_or(CYCLE.len() - 1);
        if !was_picture {
            self.view = CYCLE[(i + 1) % CYCLE.len()];
        }
    }

    fn show_picture(&mut self, index: u8, delay: u8, picture: Canvas) {
        const UNIT: u32 = 100;
        if index == 0 {
            self.pictures.clear();
        }
        if !self.pictures.is_shown() {
            self.pictures.since = self.now;
        }
        self.pictures.delay = u32::from(delay).max(1) * UNIT;
        if let Some(frame) = self.pictures.frames.get_mut(usize::from(index)) {
            *frame = Some(picture);
        }
    }

    pub fn tick(&mut self, now: u32) {
        self.now = now;
        let is_past = |due: u32| now.wrapping_sub(due) < u32::MAX / 2;
        if self.overlay.is_some_and(|(_, until)| is_past(until)) {
            self.overlay = None;
        }
        if self.pairing_until.is_some_and(is_past) {
            self.pairing_until = None;
            self.open();
        }
        if let Some((rank, due)) = self.call
            && is_past(due)
            && let Some(address) = self.phones.get(rank)
        {
            // Far enough: the answer to this call decides what comes next.
            self.call = Some((rank, now.wrapping_add(u32::MAX / 4)));
            self.act(Action::Connect(address));
        }
    }

    pub fn time(&self) -> Option<Time> {
        let (time, since) = self.time?;
        let start = (u32::from(time.hour) * 60 + u32::from(time.minute)) * 60 + u32::from(time.second);
        let seconds = (start + self.now.wrapping_sub(since) / 1_000) % 86_400;
        Some(Time {
            hour: (seconds / 3_600) as u8,
            minute: (seconds / 60 % 60) as u8,
            second: (seconds % 60) as u8,
        })
    }

    /// The picture of the moment and its brightness from 0 to 7, or nothing when the
    /// screen has to be off.
    pub fn picture(&self, levels: &Levels) -> Option<(Canvas, u8)> {
        if self.power == Power::Standby {
            return None;
        }
        let picture = match self.overlay {
            Some((Overlay::Volume, _)) => scenes::volume(self.volume),
            Some((Overlay::Battery, _)) => scenes::battery(self.battery, self.is_plugged),
            Some((Overlay::Paired, _)) => scenes::paired(),
            Some((Overlay::Sound, _)) => scenes::sound(self.sound),
            None if self.is_pairing() => scenes::pairing(self.now),
            None => match self.pictures.now(self.now) {
                Some(picture) => picture,
                None => {
                    let scenery = Scenery {
                        time: self.time(),
                        celsius: self.celsius,
                        lamp: self.lamp,
                        levels: *levels,
                        countdown: 0,
                    };
                    scenes::view(self.view, &scenery, self.now)
                }
            },
        };
        Some((picture, self.brightness))
    }
}

/// Nothing is playing.
pub const SILENCE: Levels = [0; SIZE];
