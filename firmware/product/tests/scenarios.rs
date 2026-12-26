//! A day in the life of the box.

use bluetooth::avrcp::Button;
use bluetooth::host::Notice;
use bluetooth::{Address, Event, LinkId, LinkKey};
use product::control::{Command, Deframer, View, code};
use product::{Action, Power, Product};

const PHONE: Address = Address([1; 6]);
const TABLET: Address = Address([2; 6]);
const HOME: Address = Address([3; 6]);
const FIRST: LinkId = LinkId(0);
const SECOND: LinkId = LinkId(1);

const POWER: u8 = 1;
const PLAY: u8 = 1 << 1;
const MINUS: u8 = 1 << 2;
const PLUS: u8 = 1 << 3;
const LIGHT: u8 = 1 << 4;

struct Box {
    product: Product,
    now: u32,
}

impl Box {
    fn new() -> Self {
        let mut this = Self { product: Product::new(), now: 0 };
        this.hold(0, 0); // no button held at the start
        this.product.notice(Notice::Ready { address: Address([9; 6]), version: 6 });
        this
    }

    fn knowing(phones: &[Address]) -> Self {
        let mut this = Self { product: Product::new(), now: 0 };
        this.hold(0, 0); // no button held at the start
        for address in phones {
            this.product.event(FIRST, Event::Paired { address: *address, key: LinkKey([7; 16]) });
        }
        this.actions();
        this.product.notice(Notice::Ready { address: Address([9; 6]), version: 6 });
        this
    }

    fn actions(&mut self) -> Vec<Action> {
        std::iter::from_fn(|| self.product.next_action()).collect()
    }

    fn wait(&mut self, ms: u32) {
        for _ in 0..ms / 10 {
            self.now += 10;
            self.product.tick(self.now);
        }
    }

    fn hold(&mut self, buttons: u8, ms: u32) {
        for held in std::iter::repeat_n(buttons, ms as usize / 10).chain([0; 5]) {
            self.now += 10;
            self.product.tick(self.now);
            self.product.buttons(held);
        }
    }

    fn connect(&mut self, link: LinkId, address: Address) {
        self.product.event(link, Event::Connected(address));
        self.product.event(link, Event::Secured);
    }

    fn home(&mut self, body: &[u8]) -> Vec<u8> {
        self.product.event(SECOND, Event::Home(body));
        let answers = self.actions().into_iter().filter_map(|action| match action {
            Action::SendHome(SECOND, message) => Some(message.as_bytes().to_vec()),
            _ => None,
        });
        answers.last().expect("an answer")
    }

    /// Once the last picture has gone away.
    fn is_dark(&mut self) -> bool {
        self.wait(400);
        self.product.picture(None).is_none()
    }
}

#[test]
fn a_new_box_waits_for_its_first_phone_then_closes_the_door() {
    let mut this = Box::new();
    assert_eq!(this.actions(), [Action::OpenTo { known: true, new: true }]);
    this.connect(FIRST, PHONE);
    this.product.event(FIRST, Event::Paired { address: PHONE, key: LinkKey([7; 16]) });
    assert_eq!(this.actions(), [Action::Save, Action::OpenTo { known: true, new: false }]);
    assert_eq!(this.product.key(PHONE), Some(LinkKey([7; 16])));
    assert!(!this.product.is_pairing());
}

#[test]
fn at_wake_up_the_box_calls_its_phones_one_after_the_other() {
    let mut this = Box::knowing(&[TABLET, PHONE]);
    this.wait(10);
    assert_eq!(this.actions(), [Action::OpenTo { known: true, new: false }, Action::Connect(PHONE)]);
    this.wait(5_000);
    assert_eq!(this.actions(), []);
    this.product.notice(Notice::Unreachable(PHONE));
    this.wait(3_000);
    assert_eq!(this.actions(), [Action::Connect(TABLET)]);
    this.product.notice(Notice::Unreachable(TABLET));
    this.wait(60_000);
    assert_eq!(this.actions(), []);
}

#[test]
fn standby_stops_the_music_keeps_the_home_and_music_wakes_the_box() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.connect(SECOND, HOME);
    this.product.event(SECOND, Event::HomeOpened);
    this.product.event(FIRST, Event::StreamStarted);
    this.actions();
    assert_eq!(this.product.source(), Some(FIRST));

    assert_eq!(this.home(&[code::SET_POWER, 0]), [code::ANSWER, code::SET_POWER, 0x55]);
    assert_eq!(this.product.power(), Power::Standby);
    assert!(this.is_dark());
    assert_eq!(this.product.source(), None);

    this.product.event(FIRST, Event::Disconnected(PHONE));
    assert_eq!(this.home(&[code::SET_POWER, 1])[2], 0x55);
    assert!(!this.is_dark());

    this.hold(POWER, 1_200);
    assert_eq!(this.product.power(), Power::Standby);
    assert_eq!(this.actions().last(), Some(&Action::OpenTo { known: true, new: false }));
    this.connect(FIRST, PHONE);
    assert!(this.is_dark(), "a phone that comes back does not light the room");
    this.product.event(FIRST, Event::StreamStarted);
    assert_eq!(this.product.power(), Power::On);
    assert_eq!(this.product.source(), Some(FIRST));
}

#[test]
fn standby_lets_the_phone_go_and_pauses_it_first() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.product.event(FIRST, Event::StreamStarted);
    this.actions();
    this.hold(POWER, 1_200);
    let expected = [
        Action::Press(FIRST, Button::Pause),
        Action::Disconnect(FIRST),
        Action::OpenTo { known: true, new: false },
    ];
    assert_eq!(this.actions(), expected);
    this.product.event(FIRST, Event::Disconnected(PHONE));
    this.hold(POWER, 50);
    this.wait(10);
    assert_eq!(this.actions(), [Action::OpenTo { known: true, new: false }, Action::Connect(PHONE)]);
}

#[test]
fn the_last_phone_to_play_is_heard_and_the_other_is_paused() {
    let mut this = Box::knowing(&[PHONE, TABLET]);
    this.connect(FIRST, PHONE);
    this.connect(SECOND, TABLET);
    this.product.event(FIRST, Event::StreamStarted);
    this.actions();
    this.product.event(SECOND, Event::StreamStarted);
    assert_eq!(this.product.source(), Some(SECOND));
    assert_eq!(this.actions(), [Action::Press(FIRST, Button::Pause)]);
    this.product.event(FIRST, Event::StreamSuspended);
    assert_eq!(this.product.source(), Some(SECOND));
    this.product.event(SECOND, Event::Disconnected(TABLET));
    assert_eq!(this.product.source(), None);
}

#[test]
fn buttons_drive_the_phone() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.product.event(FIRST, Event::Volume(40));
    this.actions();
    this.hold(PLUS, 50);
    assert_eq!(this.actions(), [Action::TellVolume(FIRST, 48)]);
    this.hold(PLUS, 1_100);
    assert_eq!(this.actions(), [Action::Press(FIRST, Button::Next)]);
    this.hold(PLAY, 50);
    this.product.event(FIRST, Event::Playing(true));
    this.hold(PLAY, 50);
    assert_eq!(this.actions(), [Action::Press(FIRST, Button::Play), Action::Press(FIRST, Button::Pause)]);
}

#[test]
fn plus_and_light_together_switch_the_bass_boost_and_nothing_else() {
    let mut this = Box::new();
    let volume = this.product.volume();
    for sound in [1, 0, 1] {
        this.hold(PLUS | LIGHT, 300);
        this.wait(200);
        assert_eq!(this.product.sound(), sound);
    }
    assert_eq!(this.product.volume(), volume);
}

#[test]
fn the_pairing_door_closes_by_itself() {
    let mut this = Box::knowing(&[PHONE]);
    this.actions();
    this.hold(PLAY, 1_100);
    assert!(this.product.is_pairing());
    assert_eq!(this.actions().last(), Some(&Action::OpenTo { known: true, new: true }));
    this.wait(181_000);
    assert!(!this.product.is_pairing());
    assert_eq!(this.actions(), [Action::OpenTo { known: true, new: false }]);
}

#[test]
fn the_original_application_still_works() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.actions();
    // Set the volume to 8, ask for it, show the temperature, and a command unknown to us.
    let requests: [&[u8]; 6] =
        [&[0x08, 8], &[0x09], &[0x45, 1], &[0x43, 7, 30, 2, 0xFF], &[0x42], &[0x4F, 7]];
    let mut answers = Vec::new();
    for body in requests {
        let framed = product::control::Message::new(body).framed();
        for chunk in framed.as_bytes().chunks(3) {
            this.product.event(FIRST, Event::Serial(chunk));
        }
        let mut deframer = Deframer::new();
        for action in this.actions() {
            if let Action::SendSerial(FIRST, message) = action {
                answers.extend(
                    message.framed().as_bytes().iter().filter_map(|byte| deframer.push(*byte).map(<[u8]>::to_vec)),
                );
            }
        }
    }
    let expected: [&[u8]; 6] = [
        &[4, 0x08, 0x55],
        &[4, 0x09, 0x55, 8],
        &[4, 0x45, 0x55],
        &[4, 0x43, 0x55],
        &[4, 0x42, 0x55, 7, 30, 2, 0xFF],
        &[4, 0x4F, 0xAA],
    ];
    assert_eq!(answers, expected);
}

#[test]
fn a_phone_with_the_application_stays_a_phone() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    for body in [&[code::GET_VERSION][..], &[code::GET_STATE], &[code::SET_SOUND, 0]] {
        this.product.event(FIRST, Event::Serial(product::control::Message::new(body).framed().as_bytes()));
    }
    this.actions();
    this.hold(PLAY, 80);
    let actions = this.actions();
    assert!(actions.iter().any(|action| matches!(action, Action::Press(FIRST, _))), "its music starts: {actions:?}");
}

#[test]
fn the_home_reads_the_state_of_the_box() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(SECOND, HOME);
    this.product.sensors(-3, 4_150, true);
    let state = this.home(&[code::GET_STATE]);
    assert_eq!(state[..3], [code::ANSWER, code::GET_STATE, 0x55]);
    assert_eq!(state[3..13], [1, 1, 48, 0, 0, 6, 1, 0xFD, 1, 0]);
    for set in [[code::SET_BRIGHTNESS, 81], [code::SET_LAMP, 5], [code::SET_SOUND, 1]] {
        this.home(&set);
    }
    assert_eq!(this.home(&[code::GET_STATE])[13..], [3, 5, 1], "brightness, lamp and sound");
}

#[test]
fn the_song_is_asked_shown_and_kept_in_pause() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.wait(2_000);
    this.actions();
    this.product.event(FIRST, Event::StreamStarted);
    this.wait(20_000);
    let asked = |this: &mut Box| this.actions().iter().filter(|action| **action == Action::AskTrack(FIRST)).count();
    assert_eq!(asked(&mut this), 0, "the clock needs nothing");
    this.home(&[code::SET_VIEW, 11]);
    this.wait(11_000);
    assert_eq!(asked(&mut this), 3);

    let before = this.product.picture(None);
    this.product.event(FIRST, Event::Track { title: b"One", artist: b"Two" });
    this.product.event(FIRST, Event::Position { length: Some(200_000), position: Some(65_000), is_playing: true });
    this.wait(1_000);
    let names = this.product.picture(None);
    assert_ne!(names, before);
    this.wait(9_000);
    let time = this.product.picture(None);
    assert_ne!(time, names);
    this.product.event(FIRST, Event::Playing(false));
    this.product.event(FIRST, Event::StreamSuspended);
    this.wait(8_000);
    assert_eq!(this.product.picture(None), time, "in pause, time stops");
    // What another device says is not about this song.
    this.product.event(SECOND, Event::Track { title: b"Three", artist: b"" });
    this.wait(500);
    assert_eq!(this.product.picture(None), time);
    this.product.event(FIRST, Event::Disconnected(PHONE));
    assert_eq!(this.product.picture(None), before);
}

#[test]
fn time_goes_by_and_animations_loop() {
    let mut this = Box::new();
    this.product.event(FIRST, Event::Connected(PHONE));
    this.home(&[code::SET_TIME, 26, 20, 11, 24, 23, 59, 58, 5]);
    this.wait(3_000);
    let time = this.product.time().expect("the time is set");
    assert_eq!((time.hour, time.minute, time.second), (0, 0, 1));
    for index in 0..2 {
        let mut body = vec![code::SHOW_FRAME, 0, 0x0A, 0x0A, 0x04, index, 1];
        body.extend([if index == 0 { 0x11 } else { 0x44 }; 50]);
        this.home(&body);
    }
    this.product.event(FIRST, Event::Paired { address: PHONE, key: LinkKey([7; 16]) });
    this.wait(2_000);
    let first = this.product.picture(None);
    this.wait(100);
    let second = this.product.picture(None);
    this.wait(100);
    assert_ne!(first, second);
    assert_eq!(first, this.product.picture(None));
    assert_eq!(this.home(&[code::GET_VIEW])[3], 0x0A);
    assert_eq!(Command::read(&[code::SET_VIEW, 0]), Some(Command::SetView(View::Clock)));
}

/// The menu, open on one of its items, with a field to change.
fn open_menu(this: &mut Box, item: usize) {
    this.hold(LIGHT, 1_100);
    for _ in 0..item {
        this.hold(PLUS, 50);
    }
    this.hold(LIGHT, 50);
}

#[test]
fn an_alarm_set_on_the_box_wakes_it_and_every_button_answers() {
    let mut this = Box::knowing(&[PHONE]);
    let volume = this.product.volume();
    this.home(&[code::SET_TIME, 26, 20, 11, 26, 6, 57, 0, 7]);
    open_menu(&mut this, 4);
    this.hold(PLUS, 50); // on, for 7:00
    this.hold(PLAY, 50);
    this.hold(PLAY, 50);
    this.hold(MINUS, 50); // 6:59 is 7:59
    this.hold(PLUS, 50);
    this.hold(PLAY, 50);
    this.hold(POWER, 50);
    assert_eq!(this.product.volume(), volume, "the menu keeps the buttons for itself");
    assert_eq!(this.home(&[code::GET_ALARM])[3..], [7, 0, 0, 0xFF]);
    this.home(&[code::SET_POWER, 0]);
    this.wait(179_000);
    assert_eq!((this.product.power(), this.product.ring()), (Power::On, Some(1)));
    this.wait(50_000);
    assert_eq!(this.product.ring(), Some(4), "louder and louder");

    // Any button gives nine minutes, power ends it. Neither does anything else.
    this.hold(PLUS, 2_000);
    assert_eq!((this.product.ring(), this.product.volume()), (None, volume));
    this.wait(539_000);
    assert_eq!(this.product.ring(), Some(1));
    this.hold(POWER, 1_500);
    assert_eq!((this.product.ring(), this.product.power()), (None, Power::On));
    this.wait(3_600_000);
    assert_eq!(this.product.ring(), None);
    this.wait(22 * 3_600_000);
    assert_eq!(this.product.ring(), None);
    this.wait(3_600_000 - 600_000);
    this.wait(60_000);
    assert_eq!(this.product.ring(), Some(4), "every day");
    this.home(&[code::SET_POWER, 0]);
    this.wait(1_000);
    assert_eq!(this.product.ring(), None);
}

#[test]
fn an_alarm_nobody_hears_ends_and_the_box_goes_back_to_standby() {
    let mut this = Box::knowing(&[PHONE]);
    this.home(&[code::SET_TIME, 26, 20, 11, 26, 6, 59, 59, 7]);
    this.home(&[code::SET_ALARM, 7, 0, 0, 0xFF]);
    this.home(&[code::SET_POWER, 0]);
    this.wait(5_000);
    assert!(this.product.ring().is_some());
    this.wait(600_000);
    assert_eq!((this.product.ring(), this.product.power()), (None, Power::Standby));
}

#[test]
fn the_sleep_timer_fades_the_music_then_switches_off() {
    let mut this = Box::knowing(&[PHONE]);
    open_menu(&mut this, 3);
    this.hold(PLUS, 50);
    let volume = this.product.volume();
    this.wait(600_000 - 40_000);
    assert_eq!((this.product.heard_volume(), this.home(&[code::GET_SLEEP])[3]), (volume, 1));
    this.wait(25_000);
    assert!((1..volume / 2 + 2).contains(&this.product.heard_volume()));
    this.wait(20_000);
    assert_eq!((this.product.power(), this.product.volume()), (Power::Standby, volume));
    this.hold(PLAY, 50);
    assert_eq!(this.product.heard_volume(), volume, "back as before");
}

#[test]
fn the_menu_closes_by_itself_and_the_time_set_there_is_kept() {
    let mut this = Box::knowing(&[PHONE]);
    this.actions();
    open_menu(&mut this, 5);
    this.hold(PLUS, 50);
    let time = this.product.time().expect("the time is set");
    assert_eq!((time.hour, time.minute), (13, 0));
    assert!(this.actions().iter().any(|action| matches!(action, Action::SetClock(_, None))));
    let volume = this.product.volume();
    this.wait(16_000);
    this.hold(PLUS, 50);
    assert_eq!(this.product.volume(), volume + 8, "the buttons are back");
}

#[test]
fn the_commands_of_the_original_for_music_and_power() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.product.event(FIRST, Event::StreamStarted);
    this.product.sensors(21, 3_900, false);
    assert_eq!(this.home(&[code::GET_BATTERY])[3..], 3_900u16.to_le_bytes());
    assert_eq!(this.home(&[code::GET_SOURCE])[3..], [0]);
    for (body, button) in [([0x0A, 0], Button::Pause), ([0x12, 1], Button::Next), ([0x12, 0], Button::Previous)] {
        this.product.event(SECOND, Event::Home(&body));
        assert!(this.actions().contains(&Action::Press(FIRST, button)), "{body:?}");
    }
    this.home(&[code::SET_UNIT, 1]);
    assert_eq!(this.home(&[code::GET_UNIT])[3..], [1]);
    this.home(&[code::SET_SOURCE, 9]);
    assert_eq!(this.product.power(), Power::Standby);
}

/// Something is put in the 3.5 mm input, or taken out.
fn plug(this: &mut Box, is_in: bool) {
    for _ in 0..40 {
        this.product.cable(is_in);
        this.wait(10);
    }
}

#[test]
fn a_cable_is_heard_as_soon_as_it_is_in_and_the_last_to_play_wins() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    this.product.event(FIRST, Event::StreamStarted);
    this.actions();
    for i in 0..60 {
        this.product.cable(i % 7 == 0);
    }
    assert!(!this.product.is_input_heard(), "a plug on its way in");
    plug(&mut this, true);
    assert!(this.product.is_input_heard() && this.product.source().is_none());
    assert_eq!(this.actions(), [Action::Press(FIRST, Button::Pause)]);
    this.product.event(FIRST, Event::StreamSuspended);
    // The phone plays again, then stops.
    this.product.event(FIRST, Event::StreamStarted);
    assert!(!this.product.is_input_heard() && this.product.source() == Some(FIRST));
    this.product.event(FIRST, Event::StreamSuspended);
    assert!(this.product.is_input_heard());
    plug(&mut this, false);
    assert!(!this.product.is_input_heard());
}

#[test]
fn the_play_button_silences_the_cable_and_standby_too() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(FIRST, PHONE);
    plug(&mut this, true);
    this.actions();
    assert_eq!(this.home(&[code::GET_STATE])[6], 1, "it plays, for the home too");
    this.hold(PLAY, 80);
    assert!(!this.product.is_input_heard());
    this.hold(PLAY, 80);
    assert!(this.product.is_input_heard());
    this.hold(PLUS, 1_100);
    assert_eq!(this.actions(), [], "the phone is left alone");
    this.product.set_power(Power::Standby);
    plug(&mut this, true);
    assert!(!this.product.is_input_heard() && this.product.power() == Power::Standby, "it stays off");
    plug(&mut this, false);
    plug(&mut this, true);
    assert!(this.product.is_input_heard() && this.product.power() == Power::On, "but a new cable wakes it");
}
