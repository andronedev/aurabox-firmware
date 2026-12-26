//! A day in the life of the box.

use bluetooth::avrcp::Button;
use bluetooth::host::Notice;
use bluetooth::{Address, Event, LinkId, LinkKey};
use product::control::{Command, Deframer, View, code};
use product::product::SILENCE;
use product::{Action, Power, Product};

const PHONE: Address = Address([1; 6]);
const TABLET: Address = Address([2; 6]);
const HOME: Address = Address([3; 6]);
const FIRST: LinkId = LinkId(0);
const SECOND: LinkId = LinkId(1);

const POWER: u8 = 1;
const PLAY: u8 = 1 << 1;
const PLUS: u8 = 1 << 3;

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

    fn is_dark(&self) -> bool {
        self.product.picture(&SILENCE).is_none()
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
    const LIGHT: u8 = 1 << 4;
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
    let requests: [&[u8]; 4] = [&[0x08, 8], &[0x09], &[0x45, 1], &[0x43, 7, 30, 0, 0xFF]];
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
                    message.as_bytes().iter().filter_map(|byte| deframer.push(*byte).map(<[u8]>::to_vec)),
                );
            }
        }
    }
    assert_eq!(answers, [&[4, 0x08, 0x55][..], &[4, 0x09, 0x55, 8], &[4, 0x45, 0x55], &[4, 0x43, 0xAA]]);
}

#[test]
fn the_home_reads_the_state_of_the_box() {
    let mut this = Box::knowing(&[PHONE]);
    this.connect(SECOND, HOME);
    this.product.sensors(-3, 4_150, true);
    let state = this.home(&[code::GET_STATE]);
    assert_eq!(state[..3], [code::ANSWER, code::GET_STATE, 0x55]);
    assert_eq!(state[3..], [1, 1, 48, 0, 0, 6, 1, 0xFD, 1, 0]);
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
    let first = this.product.picture(&SILENCE);
    this.wait(100);
    let second = this.product.picture(&SILENCE);
    this.wait(100);
    assert_ne!(first, second);
    assert_eq!(first, this.product.picture(&SILENCE));
    assert_eq!(this.home(&[code::GET_VIEW])[3], 0x0A);
    assert_eq!(Command::read(&[code::SET_VIEW, 0]), Some(Command::SetView(View::Clock)));
}
