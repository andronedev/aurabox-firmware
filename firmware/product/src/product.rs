//! The behaviour of the box. It is told what happens and answers with actions, so
//! that all of it runs in tests.

use bluetooth::avrcp::Button;
use bluetooth::host::{LINKS, Notice};
use bluetooth::{Address, Event, LinkId, LinkKey};
use display::{Canvas, Color, Packed, SIZE};
use sensors::{BUTTONS, Debounce, Key, battery_level};

use crate::clock::{Alarm, Clock, Date, SLEEPS, Time};
use crate::control::{self, Command, Deframer, Message, View, code};
use crate::hearing::{Hearing, Loudness};
use crate::kept::Settings;
use crate::menu::{self, Menu, Repeat, Values};
use crate::phones::Phones;
use crate::press::{Press, Presses};
use crate::scenes::{self, Beat, FOLDS, Levels, Scenery, Track};
use crate::song::Song;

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
    /// The phone is asked what it plays.
    AskTrack(LinkId),
    SendSerial(LinkId, Message),
    SendHome(LinkId, Message),
    Tune(u8, [i32; 5]),
    #[cfg(feature = "calls")]
    Call(LinkId, bluetooth::calls::Request),
    /// For the clock that goes on while the box is off. The day only when it is told.
    SetClock(Time, Option<Date>),
    /// The known phones changed: to be kept for the next start.
    Save,
}

/// Far more than one event asks for.
const ACTIONS: usize = 16;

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
/// A touch of a music button, seen.
const TRACK_TIME: u32 = 600;
/// One picture of an animation.
const STEP: u32 = 40;
/// Columns that go by in one of them, from one view to the next.
const SLIDE: usize = 2;
/// The white dots of the music fall by one row in this time.
const PEAK_FALL: u32 = 120;
/// Without a beat for this long, the music has none.
const BEAT_TIME: u32 = 1_500;
/// How often an empty battery is told.
const EMPTY_NOTICE: u32 = 60_000;

/// An alarm that nobody stops ends by itself.
const RING_TIME: u32 = 10 * 60_000;
const SNOOZE: u32 = 9 * 60;
/// The music goes down during the last seconds before sleep.
const FADE: u32 = 32;
/// A phone that has just been called and did not answer is not called again before this.
const CALL_PAUSE: u32 = 2_000;

/// A plug on its way in touches on and off.
const CABLE_CHECKS: u8 = 30;

/// Pictures sent one after the other by the original application.
const FRAMES: usize = 12;
/// Plus and light together, in the order of `BUTTONS`.
const SOUND_BUTTONS: u8 = 0b11000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    Volume,
    Battery,
    Paired,
    Connected,
    Cable,
    Sound,
    Track(Track),
}

#[derive(Clone, Copy, Default)]
struct Peer {
    address: Option<Address>,
    is_home: bool,
    is_streaming: bool,
    is_playing: bool,
}

struct Pictures {
    frames: [Option<Packed>; FRAMES],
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
        self.frames[step as usize % count].map(|picture| picture.unpacked())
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
    has_12_hours: bool,
    is_fahrenheit: bool,
    menu: Option<Menu>,
    repeat: Repeat,
    /// The view that goes out, and since when.
    leaving: Option<(View, u32)>,
    /// The screen that opens or closes, since when.
    folding: Option<u32>,
    peaks: Levels,
    peaks_since: u32,
    hearing: Hearing,
    beat_count: u32,
    last_beat: Option<u32>,
    song: Song,
    /// The link the song was asked to.
    singer: Option<LinkId>,
    told_empty: u32,
    alarm: Alarm,
    /// Since when it rings, and whether the box was on before.
    ringing: Option<(u32, bool)>,
    /// Seconds before it rings again.
    snooze: Option<u32>,
    #[cfg(feature = "calls")]
    pub(crate) calls: crate::calls::Calls,
    /// Seconds before standby, and the place in `SLEEPS` they come from.
    sleep: Option<(u32, u8)>,
    overlay: Option<(Overlay, u32)>,
    pairing_until: Option<u32>,
    phones: Phones,
    peers: [Peer; LINKS],
    /// The link that is heard.
    source: Option<LinkId>,
    /// The 3.5 mm input: whether something is in it, checks in a row that said otherwise, and
    /// whether the play button has silenced it.
    has_cable: bool,
    cable_checks: u8,
    is_input_paused: bool,
    /// The next known phone to call, and when.
    call: Option<(usize, u32)>,
    clock: Clock,
    celsius: Option<i32>,
    /// Unknown until the first measure.
    battery: Option<u32>,
    battery_mv: u16,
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
            has_12_hours: false,
            is_fahrenheit: false,
            menu: None,
            repeat: Repeat::new(),
            leaving: None,
            folding: Some(0),
            peaks: [0; SIZE],
            peaks_since: 0,
            hearing: Hearing::new(),
            beat_count: 0,
            last_beat: None,
            song: Song::new(),
            singer: None,
            told_empty: 0,
            alarm: Alarm { is_on: false, hour: 7, minute: 0, scene: 0 },
            ringing: None,
            snooze: None,
            #[cfg(feature = "calls")]
            calls: crate::calls::Calls::new(),
            sleep: None,
            overlay: None,
            pairing_until: None,
            phones: Phones::new(),
            peers: [Peer { address: None, is_home: false, is_streaming: false, is_playing: false }; LINKS],
            source: None,
            has_cable: false,
            cable_checks: 0,
            is_input_paused: false,
            call: None,
            clock: Clock::new(),
            celsius: None,
            battery: None,
            battery_mv: 0,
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

    /// What is really heard: before sleep the music goes away little by little.
    pub fn heard_volume(&self) -> u8 {
        match self.sleep {
            Some((left, _)) if left < FADE => (u32::from(self.volume) * left / FADE) as u8,
            _ => self.volume,
        }
    }

    /// How loud the alarm rings, from 1 to 4, when it does.
    pub fn ring(&self) -> Option<u32> {
        #[cfg(feature = "calls")]
        if self.is_called() {
            return Some(2);
        }
        self.ringing.map(|(since, _)| 1 + (self.now.wrapping_sub(since) / 15_000).min(3))
    }

    /// The alarm to leave to the clock of a box that switches itself off.
    pub fn alarm(&self) -> Option<Alarm> {
        Some(self.alarm).filter(|alarm| alarm.is_on && self.clock.time().is_some())
    }

    pub fn time(&self) -> Option<Time> {
        self.clock.time()
    }

    /// From the clock that goes on while the box is off.
    pub fn set_time(&mut self, time: Time) {
        self.clock.set(time, self.now);
    }

    /// Whether the last picture is still going away.
    pub fn is_closing(&self) -> bool {
        self.power == Power::Standby && self.fold_step().is_some()
    }

    fn fold_step(&self) -> Option<u32> {
        let step = self.now.wrapping_sub(self.folding?) / STEP;
        (step <= FOLDS).then_some(step)
    }

    pub fn sound(&self) -> u8 {
        self.sound
    }

    /// The link whose music is to be played, if any.
    pub fn source(&self) -> Option<LinkId> {
        self.source
    }

    /// Whether the 3.5 mm input is to be played: it is, unless a phone plays.
    pub fn is_input_heard(&self) -> bool {
        #[cfg(feature = "calls")]
        if self.is_in_call() {
            return false;
        }
        self.has_cable && !self.is_input_paused && self.source.is_none() && self.power == Power::On
    }

    /// Whether something is in the 3.5 mm input, now. To call every 10 ms.
    pub fn cable(&mut self, is_in: bool) {
        self.cable_checks = if is_in == self.has_cable { 0 } else { self.cable_checks + 1 };
        if self.cable_checks < CABLE_CHECKS {
            return;
        }
        (self.has_cable, self.cable_checks, self.is_input_paused) = (is_in, 0, false);
        if !is_in {
            // A phone that has played on is heard again.
            self.source = self.source.or_else(|| self.streaming());
            return;
        }
        // Someone has just plugged it: this is what they want to hear.
        self.set_power(Power::On);
        if let Some(link) = self.source.take() {
            self.act(Action::Press(link, Button::Pause));
        }
        self.show(Overlay::Cable);
    }

    pub fn phones(&self) -> &Phones {
        &self.phones
    }

    /// The phones kept from last time, before the radio starts.
    pub fn set_phones(&mut self, phones: Phones) {
        self.phones = phones;
    }

    pub fn settings(&self) -> Settings {
        let Self { volume, view, brightness, lamp, alarm, has_12_hours, is_fahrenheit, .. } = *self;
        // The sound that the home tunes is not kept: its filters are not.
        Settings { volume, sound: u8::from(self.sound == 1), view, brightness, lamp, alarm, has_12_hours, is_fahrenheit }
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.volume = settings.volume.min(LOUDEST_START);
        self.sound = settings.sound.min(1);
        self.view = settings.view;
        self.brightness = settings.brightness.clamp(1, 7);
        self.lamp = settings.lamp;
        self.alarm = settings.alarm;
        self.has_12_hours = settings.has_12_hours;
        self.is_fahrenheit = settings.is_fahrenheit;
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

    #[cfg(feature = "calls")]
    pub(crate) fn now(&self) -> u32 {
        self.now
    }

    pub(crate) fn act(&mut self, action: Action) {
        if self.action_count < ACTIONS {
            self.actions[(self.first_action + self.action_count) % ACTIONS] = Some(action);
            self.action_count += 1;
        }
    }

    fn open(&mut self) {
        self.act(Action::OpenTo { known: true, new: self.is_pairing() });
    }

    fn show(&mut self, overlay: Overlay) {
        let time = if matches!(overlay, Overlay::Track(_)) { TRACK_TIME } else { NOTICE_TIME };
        self.overlay = Some((overlay, self.now.wrapping_add(time)));
    }

    // Power.

    pub fn set_power(&mut self, power: Power) {
        if power == self.power {
            return;
        }
        self.power = power;
        self.folding = Some(self.now);
        (self.menu, self.leaving, self.sleep, self.overlay) = (None, None, None, None);
        self.is_input_paused = false;
        self.pairing_until = None;
        self.call = None;
        match power {
            Power::On => self.call_phones(),
            Power::Standby => {
                self.standby_since = self.now;
                self.ringing = None;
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
        if self.ringing.is_some() {
            if held != 0 {
                self.stop_ringing(held & 1 == 0);
                self.presses.forget();
            }
            self.presses.update(held, self.now);
            return;
        }
        let was_changing = core::mem::replace(&mut self.is_changing_sound, held == SOUND_BUTTONS);
        if self.is_changing_sound && !was_changing {
            self.sound = u8::from(self.sound == 0);
            self.show(Overlay::Sound);
        }
        let press = self.presses.update(held, self.now).map(|(i, press)| (BUTTONS[i].key, press));
        #[cfg(feature = "calls")]
        if self.call_picture().is_some() {
            self.menu = None;
        }
        if self.menu.is_some() {
            self.choose(held, press);
            return;
        }
        let Some((key, press)) = press else { return };
        #[cfg(feature = "calls")]
        if self.call_button(key, press) {
            return;
        }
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
                self.menu = Some(Menu::new(self.now));
                self.overlay = None;
            }
        }
    }

    /// The buttons while the menu is open.
    fn choose(&mut self, held: u8, press: Option<(Key, Press)>) {
        const MINUS: u8 = 1 << 2;
        const PLUS: u8 = 1 << 3;
        let turned = match held {
            MINUS => Some(menu::Key::Less),
            PLUS => Some(menu::Key::More),
            _ => None,
        };
        let turned = self.repeat.update(turned, self.now);
        let key = match press {
            Some((Key::Power, _) | (Key::Light, Press::Long)) => {
                self.menu = None;
                return;
            }
            Some((Key::Light | Key::Play, Press::Short)) => Some(menu::Key::Enter),
            _ => turned,
        };
        let (Some(key), Some(mut menu)) = (key, self.menu) else { return };
        let old = self.values();
        let mut new = old;
        menu.press(key, &mut new, self.now);
        self.menu = Some(menu);
        self.brightness = new.brightness;
        self.sound = if new.sound == old.sound { self.sound } else { new.sound };
        self.has_12_hours = new.has_12_hours;
        self.is_fahrenheit = new.is_fahrenheit;
        if new.lamp != old.lamp {
            (self.lamp, self.view) = (new.lamp, View::Lamp);
        }
        if new.sleep != old.sleep {
            self.set_sleep(SLEEPS[usize::from(new.sleep)]);
        }
        if new.alarm != old.alarm {
            self.set_alarm(new.alarm);
        }
        if let Some(time) = new.time
            && new.time != old.time
        {
            self.clock.set(time, self.now);
            self.act(Action::SetClock(time, None));
        }
    }

    fn values(&self) -> Values {
        Values {
            brightness: self.brightness,
            sound: self.sound.min(1),
            lamp: self.lamp,
            sleep: self.sleep.map_or(0, |(_, place)| place),
            alarm: self.alarm,
            time: self.clock.time(),
            has_12_hours: self.has_12_hours,
            is_fahrenheit: self.is_fahrenheit,
        }
    }

    // The alarm and the sleep timer.

    fn set_alarm(&mut self, alarm: Alarm) {
        (self.alarm, self.snooze) = (alarm, None);
    }

    /// Any number of minutes; the menu shows the closest choice.
    fn set_sleep(&mut self, minutes: u8) {
        let place = SLEEPS.iter().position(|choice| *choice >= minutes).unwrap_or(SLEEPS.len() - 1);
        self.sleep = (minutes > 0).then_some((u32::from(minutes) * 60, place as u8));
    }

    fn start_ringing(&mut self) {
        let was_on = self.power == Power::On;
        self.set_power(Power::On);
        (self.menu, self.snooze, self.sleep) = (None, None, None);
        self.ringing = Some((self.now, was_on));
    }

    fn stop_ringing(&mut self, is_snooze: bool) {
        self.ringing = None;
        self.snooze = is_snooze.then_some(SNOOZE);
    }

    /// Every second.
    fn second(&mut self) {
        if let Some((left, _)) = &mut self.sleep {
            *left -= 1;
            if *left == 0 {
                self.set_power(Power::Standby);
            }
        }
        let is_snoozed = self.snooze.as_mut().is_some_and(|left| {
            *left -= 1;
            *left == 0
        });
        let is_time = self.alarm.is_on
            && self.clock.time() == Time::new(self.alarm.hour, self.alarm.minute, 0);
        if is_time || is_snoozed {
            self.start_ringing();
        }
        if let Some((since, was_on)) = self.ringing
            && self.now.wrapping_sub(since) > RING_TIME
        {
            self.stop_ringing(false);
            if !was_on {
                self.set_power(Power::Standby);
            }
        }
    }

    pub fn sensors(&mut self, celsius: i32, battery_mv: u32, is_plugged: bool) {
        self.celsius = Some(celsius);
        self.battery = Some(battery_level(battery_mv));
        self.battery_mv = battery_mv as u16;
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
                if self.singer == Some(link) {
                    self.singer = None;
                    self.song.forget(self.now);
                }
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
                    // A new one is told by its pairing; the home is not a phone, but this is not known yet.
                    if self.power == Power::On && self.overlay.is_none() && self.now > 0 {
                        self.show(Overlay::Connected);
                    }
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
            Event::Playing(is_playing) => {
                peer.is_playing = is_playing;
                if self.singer == Some(link) {
                    self.song.set_playing(is_playing, self.now);
                    self.song.ask_soon(self.now);
                }
            }
            Event::TrackChanged if self.singer == Some(link) => self.song.ask_soon(self.now),
            #[cfg(not(feature = "calls"))]
            Event::Track { title, artist } if self.singer == Some(link) => {
                self.song.set_names(title, artist, self.now);
            }
            Event::Position { length, position, is_playing } if self.singer == Some(link) => {
                self.song.set_position(length, position, is_playing, self.now);
            }
            Event::TrackChanged | Event::Track { .. } | Event::Position { .. } => {}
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
                        self.act(Action::SendSerial(link, answer));
                    }
                }
            }
            Event::HomeOpened => peer.is_home = true,
            Event::HomeClosed => peer.is_home = false,
            Event::Home(body) => {
                let answer = self.obey(link, body);
                self.act(Action::SendHome(link, answer));
            }
            #[cfg(feature = "calls")]
            Event::Call(_) | Event::VoiceStarted | Event::VoiceStopped => self.call_event(link, event),
            #[cfg(feature = "calls")]
            Event::Voice(_) => {}
            Event::StreamConfigured(_)
            | Event::Media(_)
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
            self.source = self.streaming();
        }
    }

    fn streaming(&self) -> Option<LinkId> {
        self.peers.iter().position(|peer| peer.is_streaming).map(|i| LinkId(i as u8))
    }

    /// Executes a command and returns its answer.
    fn obey(&mut self, link: LinkId, body: &[u8]) -> Message {
        let Some(name) = body.first().copied() else { return control::refused(0) };
        let Some(command) = Command::read(body) else { return control::refused(name) };
        let mut values = [0; 13];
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
            Command::GetPlaying => answer(&[self.is_playing().into()]),
            Command::SetTime(time, date) => {
                self.clock.set(time, self.now);
                self.act(Action::SetClock(time, Some(date)));
            }
            Command::SetAlarm(alarm) => self.set_alarm(alarm),
            Command::GetAlarm => {
                let Alarm { is_on, hour, minute, scene } = self.alarm;
                answer(&[hour, minute, scene, if is_on { 0xFF } else { 0 }]);
            }
            Command::SetSleep(minutes) => self.set_sleep(minutes),
            Command::GetSleep => answer(&[self.sleep.map_or(0, |(left, _)| left.div_ceil(60) as u8)]),
            Command::SetFahrenheit(is_fahrenheit) => self.is_fahrenheit = is_fahrenheit,
            Command::GetFahrenheit => answer(&[self.is_fahrenheit.into()]),
            Command::GetBattery => answer(&self.battery_mv.to_le_bytes()),
            Command::GetSource => answer(&[0]),
            Command::Play(on) => self.press(if on { Button::Play } else { Button::Pause }),
            Command::SetBrightness(level) => self.brightness = (u32::from(level) * 8 / 211).min(7) as u8,
            Command::Show(picture) => self.show_picture(0, 0, picture),
            Command::ShowFrame { index, delay, picture } => self.show_picture(index, delay, picture),
            Command::SetView(view) => {
                self.pictures.clear();
                self.change_view(view);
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
            Command::GetVersion => answer(&control::VERSION),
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

    fn state(&self) -> [u8; 13] {
        const FORMAT: u8 = 1;
        let celsius = self.celsius.unwrap_or(i32::from(i8::MIN)).clamp(i8::MIN.into(), i8::MAX.into()) as i8;
        [
            FORMAT,
            u8::from(self.power == Power::On),
            self.volume,
            u8::from(self.is_playing()),
            View::ALL.iter().position(|view| *view == self.view).unwrap_or(0) as u8,
            self.battery.unwrap_or(0) as u8,
            u8::from(self.is_plugged),
            celsius.to_le_bytes()[0],
            self.peers.iter().filter(|peer| peer.address.is_some()).count() as u8,
            u8::from(self.is_pairing()),
            self.brightness,
            self.lamp as u8,
            self.sound | u8::from(self.has_12_hours) << 2,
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

    fn is_playing(&self) -> bool {
        self.source.is_some() || self.is_input_heard()
    }

    /// Whether the music buttons are for the 3.5 mm input: what plays there cannot be driven,
    /// only silenced.
    fn is_input_chosen(&self) -> bool {
        self.has_cable && self.source.is_none() && self.power == Power::On
    }

    fn press(&mut self, button: Button) {
        if self.is_input_chosen() {
            match button {
                Button::Pause => self.is_input_paused = true,
                Button::Play => self.is_input_paused = false,
                _ => return,
            }
        } else if let Some(link) = self.player() {
            self.act(Action::Press(link, button));
        } else {
            return;
        }
        if self.power == Power::On {
            self.show(Overlay::Track(match button {
                Button::Next => Track::Next,
                Button::Previous => Track::Previous,
                Button::Pause => Track::Pause,
                _ => Track::Play,
            }));
        }
    }

    fn play_pause(&mut self) {
        if self.is_input_chosen() {
            return self.press(if self.is_input_paused { Button::Play } else { Button::Pause });
        }
        match self.player() {
            Some(link) => {
                let peer = self.peers[usize::from(link.0)];
                self.press(if peer.is_playing || peer.is_streaming { Button::Pause } else { Button::Play });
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
        // The original's order, then ours. The countdown needs the application.
        const CYCLE: [View; 11] = [
            View::Clock,
            View::Temperature,
            View::Song,
            View::Music,
            View::Pulse,
            View::Fire,
            View::Rain,
            View::Forest,
            View::Rainbow,
            View::Party,
            View::Lamp,
        ];
        let was_picture = self.pictures.is_shown();
        self.pictures.clear();
        let i = CYCLE.iter().position(|view| *view == self.view).unwrap_or(CYCLE.len() - 1);
        if !was_picture {
            self.change_view(CYCLE[(i + 1) % CYCLE.len()]);
        }
    }

    fn change_view(&mut self, view: View) {
        if view != self.view {
            self.leaving = Some((self.view, self.now));
            self.view = view;
        }
    }

    fn show_picture(&mut self, index: u8, delay: u8, picture: Packed) {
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
        while self.clock.step(now) {
            self.second();
        }
        if self.menu.is_some_and(|menu| menu.is_forgotten(now)) {
            self.menu = None;
        }
        if self.is_empty() && self.power == Power::On && now.wrapping_sub(self.told_empty) > EMPTY_NOTICE {
            self.told_empty = now;
            self.show(Overlay::Battery);
        }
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
        self.follow_song();
    }

    /// The views that tell the track, or on which the name of a new one goes by.
    fn has_names(&self) -> bool {
        matches!(self.view, View::Song | View::Music | View::Pulse)
    }

    /// Asks the phone that is heard what it plays, when the view tells it.
    fn follow_song(&mut self) {
        // A phone in pause stays: its track is still there.
        if self.source.is_some() && self.singer != self.source {
            self.singer = self.source;
            self.song.forget(self.now);
        }
        if let Some(link) = self.singer
            && self.power == Power::On
            && self.has_names()
            && self.song.has_to_ask(self.now)
        {
            self.act(Action::AskTrack(link));
        }
    }

    fn is_empty(&self) -> bool {
        self.battery == Some(0) && !self.is_plugged
    }

    /// The picture of the moment and its brightness from 0 to 7, or nothing when the
    /// screen has to be off. `loudness` is the music since the last picture, when there is some.
    pub fn picture(&mut self, loudness: Option<&Loudness>) -> Option<(Canvas, u8)> {
        let folding = self.fold_step();
        let step = match (self.power, folding) {
            (Power::Standby, None | Some(FOLDS)) => return None,
            (Power::Standby, Some(step)) => step,
            (Power::On, Some(step)) => FOLDS - step,
            (Power::On, None) => 0,
        };
        let (levels, has_beat) = match loudness {
            Some(loudness) => self.hearing.hear(loudness),
            None => ([0; SIZE], false),
        };
        self.follow_peaks(&levels);
        if has_beat {
            self.beat_count = self.beat_count.wrapping_add(1);
            self.last_beat = Some(self.now);
        }
        self.last_beat = self.last_beat.filter(|last| self.now.wrapping_sub(*last) < BEAT_TIME);
        let mut picture = self.content(&levels);
        if step > 0 {
            picture = scenes::fold(&picture, step);
        }
        Some((picture, if self.ringing.is_some() { 7 } else { self.brightness }))
    }

    fn follow_peaks(&mut self, levels: &Levels) {
        let falls = self.now.wrapping_sub(self.peaks_since) >= PEAK_FALL;
        if falls {
            self.peaks_since = self.now;
        }
        for (peak, level) in self.peaks.iter_mut().zip(levels) {
            *peak = (*level).max(peak.saturating_sub(falls.into()));
        }
    }

    fn content(&mut self, levels: &Levels) -> Canvas {
        let now = self.now;
        if let Some((since, _)) = self.ringing {
            return scenes::sunrise(self.clock.time(), self.has_12_hours, now.wrapping_sub(since));
        }
        if let Some((overlay, _)) = self.overlay {
            return match overlay {
                Overlay::Volume => scenes::volume(self.volume),
                Overlay::Battery => scenes::battery(self.battery.unwrap_or(0), self.is_plugged),
                Overlay::Paired => scenes::paired(),
                Overlay::Connected => scenes::connected(),
                Overlay::Cable => scenes::cable(),
                Overlay::Sound => scenes::sound(self.sound),
                Overlay::Track(track) => scenes::track(track),
            };
        }
        #[cfg(feature = "calls")]
        if let Some(picture) = self.call_picture() {
            return picture;
        }
        if let Some(menu) = &self.menu {
            return scenes::menu(menu, &self.values(), now);
        }
        if self.is_pairing() {
            return scenes::pairing(now);
        }
        if let Some(picture) = self.pictures.now(now) {
            return picture;
        }
        let is_told = !self.is_input_heard();
        #[cfg(not(feature = "calls"))]
        if is_told
            && self.has_names()
            && let Some(names) = self.song.names(self.view == View::Song, now)
        {
            return names;
        }
        let scenery = Scenery {
            time: self.clock.time(),
            has_12_hours: self.has_12_hours,
            celsius: self.celsius,
            is_fahrenheit: self.is_fahrenheit,
            lamp: self.lamp,
            levels: *levels,
            peaks: self.peaks,
            beat: Beat { count: self.beat_count, age: self.last_beat.map(|last| now.wrapping_sub(last)) },
            progress: self.song.progress(now).filter(|_| is_told),
            countdown: 0,
        };
        let picture = scenes::view(self.view, &scenery, now);
        let Some((old, since)) = self.leaving else { return picture };
        let step = (now.wrapping_sub(since) / STEP + 1) as usize * SLIDE;
        if step >= SIZE {
            self.leaving = None;
            return picture;
        }
        scenes::slide(&scenes::view(old, &scenery, now), &picture, step)
    }
}
