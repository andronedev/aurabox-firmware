//! Phone calls: the hands-free side of the Hands-Free Profile, spoken in AT commands
//! over a serial port of its own. The phone opens it, and the sound of a call too.

use crate::host::Event;

/// The number of the port, published over SDP.
pub const PORT: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Call {
    #[default]
    None,
    Incoming,
    Outgoing,
    Active,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Answer,
    /// Refuses a call, ends another.
    HangUp,
}

/// Each is sent once the one before is answered: what we can do (only the volume), what
/// the phone counts, its values, and the wish to be told of changes.
const START: [&[u8]; 4] = [b"AT+BRSF=16\r", b"AT+CIND=?\r", b"AT+CIND?\r", b"AT+CMER=3,0,0,1\r"];
/// Of the volume, for both sides.
pub const LOUDEST: u8 = 15;

pub struct Calls {
    /// The commands of `START` already answered.
    step: usize,
    is_waiting: bool,
    wanted: Option<Request>,
    line: [u8; 96],
    length: usize,
    /// Where the phone counts calls, and calls being set up. From 1; 0 is unknown.
    places: [u8; 2],
    values: [u8; 2],
    call: Call,
}

impl Calls {
    pub const fn new() -> Self {
        Self {
            step: 0,
            is_waiting: false,
            wanted: None,
            line: [0; 96],
            length: 0,
            places: [0; 2],
            values: [0; 2],
            call: Call::None,
        }
    }

    pub fn ask(&mut self, request: Request) {
        self.wanted = Some(request);
    }

    /// The next command for the phone. `sent` tells that it left.
    pub fn to_send(&self) -> Option<&'static [u8]> {
        if self.is_waiting {
            return None;
        }
        START.get(self.step).copied().or(self.wanted.map(|request| match request {
            Request::Answer => &b"ATA\r"[..],
            Request::HangUp => &b"AT+CHUP\r"[..],
        }))
    }

    pub fn sent(&mut self) {
        self.is_waiting = true;
        if self.step >= START.len() {
            self.wanted = None;
        }
    }

    pub fn receive(&mut self, bytes: &[u8], notify: &mut dyn FnMut(Event<'_>)) {
        for byte in bytes {
            if !matches!(byte, b'\r' | b'\n') {
                // The end of a long line tells nothing we need.
                if let Some(room) = self.line.get_mut(self.length) {
                    *room = *byte;
                    self.length += 1;
                }
                continue;
            }
            let (line, length) = (self.line, core::mem::take(&mut self.length));
            self.read(&line[..length], notify);
        }
        let call = match self.values {
            [0, 0] => Call::None,
            [0, 1] => Call::Incoming,
            [0, _] => Call::Outgoing,
            _ => Call::Active,
        };
        if core::mem::replace(&mut self.call, call) != call {
            notify(Event::Call(call));
        }
    }

    fn read(&mut self, line: &[u8], notify: &mut dyn FnMut(Event<'_>)) {
        if line == b"OK" || line == b"ERROR" {
            self.is_waiting = false;
            self.step = (self.step + 1).min(START.len());
        } else if let Some(rest) = line.strip_prefix(b"+CIND:") {
            if rest.iter().any(|byte| *byte == b'"') {
                // ("call",(0,1)),("callsetup",(0-3)): the names are between quotes.
                for (i, name) in (1..).zip(rest.split(|byte| *byte == b'"').skip(1).step_by(2)) {
                    match name {
                        b"call" => self.places[0] = i,
                        b"callsetup" => self.places[1] = i,
                        _ => {}
                    }
                }
            } else {
                for (i, value) in (1..).zip(rest.split(|byte| *byte == b',')) {
                    self.set(i, number(value));
                }
            }
        } else if let Some(rest) = line.strip_prefix(b"+CIEV:") {
            let mut parts = rest.split(|byte| *byte == b',').map(number);
            if let (Some(place), Some(value)) = (parts.next(), parts.next()) {
                self.set(place, value);
            }
        } else if let Some(rest) = line.strip_prefix(b"+VGS") {
            let volume = u32::from(number(rest).min(LOUDEST));
            notify(Event::Volume((volume * 127 / u32::from(LOUDEST)) as u8));
        }
    }

    fn set(&mut self, place: u8, value: u8) {
        for (own, kept) in self.places.iter().zip(&mut self.values) {
            if *own == place && place != 0 {
                *kept = value;
            }
        }
    }
}

/// The digits of a text, whatever is around them.
fn number(text: &[u8]) -> u8 {
    let digits = text.iter().filter(|byte| byte.is_ascii_digit());
    digits.fold(0u8, |number, digit| number.saturating_mul(10).saturating_add(digit - b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the phone says, piece by piece, and the calls it tells of.
    fn hear(calls: &mut Calls, text: &str) -> Vec<Call> {
        let mut heard = Vec::new();
        for piece in text.as_bytes().chunks(7) {
            calls.receive(piece, &mut |event| {
                if let Event::Call(call) = event {
                    heard.push(call);
                }
            });
        }
        heard
    }

    fn started() -> Calls {
        let mut calls = Calls::new();
        let answers = [
            "\r\n+BRSF: 871\r\n\r\nOK\r\n",
            "\r\n+CIND: (\"service\",(0-1)),(\"call\",(0-1)),(\"callsetup\",(0-3)),(\"battchg\",(0-5)),(\"signal\",(0-5)),(\"roam\",(0-1)),(\"callheld\",(0-2))\r\n\r\nOK\r\n",
            "\r\n+CIND: 1,0,0,5,4,0,0\r\n\r\nOK\r\n",
            "\r\nOK\r\n",
        ];
        for (command, answer) in START.into_iter().zip(answers) {
            assert_eq!(calls.to_send(), Some(command));
            calls.sent();
            assert_eq!(calls.to_send(), None);
            assert_eq!(hear(&mut calls, answer), []);
        }
        assert_eq!(calls.to_send(), None);
        calls
    }

    #[test]
    fn a_call_rings_is_answered_and_ends() {
        let mut calls = started();
        assert_eq!(hear(&mut calls, "\r\n+CIEV: 3,1\r\n\r\nRING\r\n"), [Call::Incoming]);
        calls.ask(Request::Answer);
        assert_eq!(calls.to_send(), Some(&b"ATA\r"[..]));
        calls.sent();
        assert_eq!(hear(&mut calls, "\r\nOK\r\n\r\n+CIEV: 2,1\r\n\r\n+CIEV: 3,0\r\n"), [Call::Active]);
        calls.ask(Request::HangUp);
        assert_eq!(calls.to_send(), Some(&b"AT+CHUP\r"[..]));
        calls.sent();
        assert_eq!(hear(&mut calls, "\r\nOK\r\n\r\n+CIEV: 2,0\r\n"), [Call::None]);
        assert_eq!(calls.to_send(), None);
    }

    #[test]
    fn the_phone_calls_someone_and_sets_the_volume() {
        let mut calls = started();
        assert_eq!(hear(&mut calls, "\r\n+CIEV: 3,2\r\n\r\n+CIEV: 3,3\r\n"), [Call::Outgoing]);
        let mut volume = None;
        calls.receive(b"\r\n+VGS=15\r\n", &mut |event| {
            if let Event::Volume(value) = event {
                volume = Some(value);
            }
        });
        assert_eq!(volume, Some(127));
    }
}
