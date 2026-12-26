//! The commands of the original application, kept so that it still works, and ours.
//!
//! On the serial port a command is `01 | length | command | data | checksum | 02`,
//! with 01, 02 and 03 escaped inside. On the channel of the home, where packets keep
//! their bounds, it is `command | data`.

use display::{Color, Packed};

use crate::clock::{Alarm, Date, Time};

const START: u8 = 1;
const END: u8 = 2;
const ESCAPE: u8 = 3;

/// The longest command, an animation frame, takes 58 bytes.
const LONGEST: usize = 96;

/// Puts commands back together from a stream of bytes.
pub struct Deframer {
    bytes: [u8; LONGEST],
    length: usize,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Outside,
    Inside,
    Escaped,
}

impl Default for Deframer {
    fn default() -> Self {
        Self::new()
    }
}

impl Deframer {
    pub const fn new() -> Self {
        Self { bytes: [0; LONGEST], length: 0, state: State::Outside }
    }

    /// Returns the command and its data once the last byte is in.
    pub fn push(&mut self, byte: u8) -> Option<&[u8]> {
        match (self.state, byte) {
            (_, START) => {
                self.length = 0;
                self.state = State::Inside;
            }
            (State::Outside, _) => {}
            (_, END) => {
                self.state = State::Outside;
                return open(&self.bytes[..self.length]);
            }
            (State::Inside, ESCAPE) => self.state = State::Escaped,
            (state, byte) => {
                let byte = if state == State::Escaped { byte.wrapping_sub(ESCAPE) } else { byte };
                self.state = State::Inside;
                match self.bytes.get_mut(self.length) {
                    Some(room) => {
                        *room = byte;
                        self.length += 1;
                    }
                    None => self.state = State::Outside,
                }
            }
        }
        None
    }
}

fn open(frame: &[u8]) -> Option<&[u8]> {
    let (covered, check) = frame.split_last_chunk::<2>()?;
    let (length, body) = covered.split_first_chunk::<2>()?;
    let sound = usize::from(u16::from_le_bytes(*length)) == body.len() + 2 && u16::from_le_bytes(*check) == sum(covered);
    (sound && !body.is_empty()).then_some(body)
}

fn sum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum, byte| sum.wrapping_add(u16::from(*byte)))
}

/// Bytes ready to be sent, at most `N`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bytes<const N: usize> {
    bytes: [u8; N],
    length: u8,
}

/// An answer: small, for many of them wait their turn.
pub type Message = Bytes<16>;
/// The same on the serial port, once escaped.
pub type Frame = Bytes<40>;

impl<const N: usize> Bytes<N> {
    const EMPTY: Self = Self { bytes: [0; N], length: 0 };

    fn push(&mut self, byte: u8) {
        self.bytes[usize::from(self.length)] = byte;
        self.length += 1;
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length.into()]
    }
}

impl Message {
    /// At most 16 bytes.
    pub fn new(body: &[u8]) -> Self {
        let mut message = Self::EMPTY;
        for byte in body {
            message.push(*byte);
        }
        message
    }

    /// As the serial port expects it.
    #[inline(never)]
    pub fn framed(&self) -> Frame {
        let body = self.as_bytes();
        let length = (body.len() as u16 + 2).to_le_bytes();
        let check = sum(&length).wrapping_add(sum(body)).to_le_bytes();
        let mut frame = Frame::EMPTY;
        frame.push(START);
        for byte in length.iter().chain(body).chain(&check) {
            if (START..=ESCAPE).contains(byte) {
                frame.push(ESCAPE);
                frame.push(byte + ESCAPE);
            } else {
                frame.push(*byte);
            }
        }
        frame.push(END);
        frame
    }
}

/// The screens. The original application knows the first eight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Clock,
    Temperature,
    Lamp,
    Music,
    Forest,
    Party,
    Rainbow,
    Countdown,
    Pulse,
    Fire,
    Rain,
    Song,
}

impl View {
    pub const ALL: [Self; 12] = [
        Self::Clock,
        Self::Temperature,
        Self::Lamp,
        Self::Music,
        Self::Forest,
        Self::Party,
        Self::Rainbow,
        Self::Countdown,
        Self::Pulse,
        Self::Fire,
        Self::Rain,
        Self::Song,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetVolume(u8),
    GetVolume,
    GetPlaying,
    SetTime(Time, Date),
    /// 0 is off, 255 the brightest.
    SetBrightness(u8),
    Show(Packed),
    ShowFrame { index: u8, delay: u8, picture: Packed },
    SetView(View),
    GetView,
    SetLamp(Color),
    SetAlarm(Alarm),
    GetAlarm,
    /// Minutes, 0 for none.
    SetSleep(u8),
    GetSleep,
    SetFahrenheit(bool),
    GetFahrenheit,
    GetBattery,
    GetSource,
    Play(bool),
    // Ours.
    SetPower(bool),
    GetState,
    GetVersion,
    SetPairing(bool),
    PlayPause,
    Next,
    Previous,
    /// From 0 to 2.
    SetSound(u8),
    /// One filter of the third sound: see `player::shaper`.
    Tune(u8, [i32; 5]),
}

pub mod code {
    pub const ANSWER: u8 = 0x04;
    pub const SET_SOURCE: u8 = 0x05;
    pub const SET_VOLUME: u8 = 0x08;
    pub const GET_VOLUME: u8 = 0x09;
    pub const PLAY: u8 = 0x0A;
    pub const GET_PLAYING: u8 = 0x0B;
    pub const GET_BATTERY: u8 = 0x10;
    pub const SKIP: u8 = 0x12;
    pub const GET_SOURCE: u8 = 0x13;
    pub const SET_TIME: u8 = 0x18;
    pub const SET_BRIGHTNESS: u8 = 0x32;
    pub const GET_SLEEP: u8 = 0x3E;
    pub const SET_SLEEP: u8 = 0x40;
    pub const GET_ALARM: u8 = 0x42;
    pub const SET_ALARM: u8 = 0x43;
    pub const SHOW: u8 = 0x44;
    pub const SET_VIEW: u8 = 0x45;
    pub const GET_VIEW: u8 = 0x46;
    pub const SET_LAMP: u8 = 0x47;
    pub const SHOW_FRAME: u8 = 0x49;
    pub const SET_UNIT: u8 = 0x4C;
    pub const GET_UNIT: u8 = 0x4D;
    // Ours, in a range where the original firmware has no command.
    pub const SET_POWER: u8 = 0xE0;
    pub const GET_STATE: u8 = 0xE1;
    pub const SET_PAIRING: u8 = 0xE2;
    pub const PLAY_PAUSE: u8 = 0xE3;
    pub const NEXT: u8 = 0xE4;
    pub const PREVIOUS: u8 = 0xE5;
    pub const SET_SOUND: u8 = 0xE6;
    pub const TUNE: u8 = 0xE7;
    pub const GET_VERSION: u8 = 0xE8;
}

/// Of the firmware, as in `Cargo.toml`, then 1 for the build with phone calls.
pub const VERSION: [u8; 4] = [1, 1, 0, cfg!(feature = "calls") as u8];

const DONE: u8 = 0x55;
const REFUSED: u8 = 0xAA;

pub fn accepted(command: u8, values: &[u8]) -> Message {
    let mut message = Message::new(&[code::ANSWER, command, DONE]);
    for value in &values[..values.len().min(13)] {
        message.push(*value);
    }
    message
}

pub fn refused(command: u8) -> Message {
    Message::new(&[code::ANSWER, command, REFUSED])
}

impl Command {
    pub fn read(body: &[u8]) -> Option<Self> {
        let (command, data) = body.split_first()?;
        Some(match (*command, data) {
            (code::SET_VOLUME, [level, ..]) => Self::SetVolume(*level),
            // Bluetooth, the only source, and the one that means off.
            (code::SET_SOURCE, [0, ..]) => Self::SetPower(true),
            (code::SET_SOURCE, [9, ..]) => Self::SetPower(false),
            (code::GET_SOURCE, _) => Self::GetSource,
            (code::PLAY, [on, ..]) => Self::Play(*on != 0),
            (code::SKIP, [0, ..]) => Self::Previous,
            (code::SKIP, [1, ..]) => Self::Next,
            (code::SKIP, _) => Self::PlayPause,
            (code::GET_BATTERY, _) => Self::GetBattery,
            (code::GET_VOLUME, _) => Self::GetVolume,
            (code::GET_PLAYING, _) => Self::GetPlaying,
            // The month counts from 0 and the weekday from Sunday, 1.
            (code::SET_TIME, &[year, _, month, day, hour, minute, second, ref rest @ ..]) => {
                let weekday = rest.first().map_or(0, |day| day.wrapping_sub(1) % 7);
                Self::SetTime(Time::new(hour, minute, second)?, Date { year, month: month + 1, day, weekday })
            }
            (code::SET_ALARM, &[hour, minute, scene, on, ..]) if hour < 24 && minute < 60 => {
                Self::SetAlarm(Alarm { is_on: on != 0, hour, minute, scene: scene & 3 })
            }
            (code::GET_ALARM, _) => Self::GetAlarm,
            (code::SET_SLEEP, &[minutes, _, on, ..]) => Self::SetSleep(if on == 0 { 0 } else { minutes }),
            (code::GET_SLEEP, _) => Self::GetSleep,
            (code::SET_UNIT, [unit, ..]) => Self::SetFahrenheit(*unit != 0),
            (code::GET_UNIT, _) => Self::GetFahrenheit,
            (code::SET_BRIGHTNESS, [level, ..]) => Self::SetBrightness(*level),
            (code::SHOW, [_, _, _, _, pixels @ ..]) => Self::Show(read_picture(pixels)?),
            (code::SHOW_FRAME, [_, _, _, _, index, delay, pixels @ ..]) => {
                Self::ShowFrame { index: *index, delay: *delay, picture: read_picture(pixels)? }
            }
            (code::SET_VIEW, [view, ..]) => Self::SetView(*View::ALL.get(usize::from(*view))?),
            (code::GET_VIEW, _) => Self::GetView,
            (code::SET_LAMP, [color, ..]) => Self::SetLamp(read_color(*color)?),
            (code::SET_POWER, [on @ (0 | 1)]) => Self::SetPower(*on == 1),
            (code::GET_STATE, []) => Self::GetState,
            (code::GET_VERSION, []) => Self::GetVersion,
            (code::SET_PAIRING, [on @ (0 | 1)]) => Self::SetPairing(*on == 1),
            (code::PLAY_PAUSE, []) => Self::PlayPause,
            (code::NEXT, []) => Self::Next,
            (code::PREVIOUS, []) => Self::Previous,
            (code::SET_SOUND, [sound @ 0..=2]) => Self::SetSound(*sound),
            (code::TUNE, [place @ 0..=3, values @ ..]) if values.len() == 20 => {
                let mut words = [0; 5];
                for (word, bytes) in words.iter_mut().zip(values.chunks_exact(4)) {
                    *word = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                }
                Self::Tune(*place, words)
            }
            _ => return None,
        })
    }
}

fn read_color(value: u8) -> Option<Color> {
    Color::from_bits(value)
}

/// Two pixels per byte, the low half first, row by row.
fn read_picture(bytes: &[u8]) -> Option<Packed> {
    bytes.try_into().ok().map(Packed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use display::Canvas;

    fn unframe(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut deframer = Deframer::new();
        bytes.iter().filter_map(|byte| deframer.push(*byte).map(<[u8]>::to_vec)).collect()
    }

    #[test]
    fn the_version_is_the_one_of_the_release() {
        let [major, minor, patch, _] = VERSION;
        assert_eq!(format!("{major}.{minor}.{patch}"), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn a_frame_of_the_original_application_is_understood() {
        // "Set the view to temperature": the 1 and the 3 travel escaped.
        let frame = [0x01, 0x03, 0x07, 0x00, 0x45, 0x03, 0x04, 0x4A, 0x00, 0x02];
        assert_eq!(unframe(&frame), [[0x45, 0x01]]);
        assert_eq!(Command::read(&[0x45, 0x01]), Some(Command::SetView(View::Temperature)));
    }

    #[test]
    fn answers_survive_the_escaping_and_the_noise() {
        for value in 0..=255 {
            let message = accepted(code::GET_VOLUME, &[value, 1, 2, 3]);
            let mut bytes = vec![0x99, 0x01, 0x07];
            bytes.extend(message.framed().as_bytes());
            assert_eq!(unframe(&bytes), [message.as_bytes()]);
        }
    }

    #[test]
    fn a_damaged_or_endless_frame_is_dropped() {
        let mut frame = accepted(code::GET_VIEW, &[9]).framed().as_bytes().to_vec();
        frame[4] ^= 0x10;
        assert!(unframe(&frame).is_empty());
        assert!(unframe(&[&[1][..], &[7; 500], &[2]].concat()).is_empty());
        assert!(unframe(&[1, 2, 1, 4, 2, 1, 4, 0, 4, 0, 2]).is_empty());
    }

    #[test]
    fn pictures_are_read_low_half_first() {
        let mut body = vec![code::SHOW, 0, 0x0A, 0x0A, 0x04];
        body.extend([0; 50]);
        body[5] = 0x21;
        body[54] = 0x70;
        let Some(Command::Show(picture)) = Command::read(&body) else { panic!("a picture") };
        let mut expected = Canvas::from_fn(|_, _| Color::Black);
        expected.set(0, 0, Color::Red);
        expected.set(1, 0, Color::Green);
        expected.set(9, 9, Color::White);
        assert_eq!(picture.unpacked(), expected);
        assert_eq!(Command::read(&body[..54]), None);
    }
}
