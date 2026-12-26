//! The sound of a call, both ways. The microphone works as long as it lasts, and never else.

use board::recorder::{self, Source};
use board::radio::Radio;
use board::sound::Rate;
use board::time;
use player::Player;

/// Of the converter during a call.
pub const RATE: Rate = Rate::Cd;
/// The waiting line of the player, in milliseconds.
const LINE: u32 = 30;
/// The most bytes in a packet of the microphone.
const PACKET: usize = 60;

pub struct Voice {
    is_on: bool,
    /// Bytes to send: as many as came. The radio sets the pace of both ways.
    owed: usize,
    /// The recorder is not exactly at 8 kHz: samples of it for one sent, and where the next
    /// one falls between the last two, in 65536ths.
    step: i32,
    place: i32,
    last: [i32; 2],
    /// Until when what the speaker says may come back through the microphone.
    loud_until: u32,
    /// Of the microphone, in 256ths.
    gain: i32,
}

impl Voice {
    pub const fn new() -> Self {
        Self { is_on: false, owed: 0, step: 0, place: 0, last: [0; 2], loud_until: 0, gain: 0 }
    }

    /// Starts or ends with the call. Returns whether the speaker belongs to it.
    pub fn follow(&mut self, is_on: bool, player: &mut Player) -> bool {
        if is_on != self.is_on {
            *self = Self { is_on, ..Self::new() };
            if is_on {
                player.start_raw(player::VOICE_RATE, LINE, RATE.hertz());
                // In 65536ths of 8 kHz.
                self.step = ((recorder::open(Source::Microphone) << 13) / 1_000) as i32;
            } else {
                recorder::close();
                player.stop();
            }
        }
        is_on
    }

    /// What the other side says.
    pub fn heard(&mut self, bytes: &[u8]) {
        const LOUD: u32 = 1_000;
        /// The waiting lines, the room, and the end of a word.
        const ECHO: u32 = 250;
        self.owed = (self.owed + bytes.len()).min(4 * PACKET);
        let samples = bytes.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]]));
        let sum: u32 = samples.map(|sample| u32::from(sample.unsigned_abs())).sum();
        if sum * 2 > LOUD * bytes.len() as u32 {
            self.loud_until = time::now().wrapping_add(ECHO);
        }
    }

    fn next(&mut self) -> i32 {
        self.place += self.step;
        while self.place >= 1 << 16 {
            self.place -= 1 << 16;
            // The last one again when nothing waits: the first moments of a call.
            self.last = [self.last[1], recorder::pop().map_or(self.last[1], i32::from)];
        }
        let [before, after] = self.last;
        before + ((after - before) * (self.place >> 2) >> 14)
    }

    /// Sends the microphone. The phone removes the echo; we help it by lowering the microphone
    /// while the other side speaks.
    pub fn speak(&mut self, handle: u16, is_muted: bool, radio: &mut Radio) {
        const VOICE: u8 = 3;
        while self.owed > 0 && radio.can_send() {
            let length = self.owed.min(PACKET);
            self.owed -= length;
            let is_loud = self.loud_until.wrapping_sub(time::now()) < u32::MAX / 2;
            let wanted = if is_muted { 0 } else if is_loud { 32 } else { 256 };
            let [low, high] = handle.to_le_bytes();
            for byte in [VOICE, low, high, length as u8] {
                radio.send_byte(byte);
            }
            for _ in 0..length / 2 {
                let sample = self.next();
                self.gain += (wanted - self.gain).signum() * 2;
                for byte in ((sample * self.gain >> 8) as i16).to_le_bytes() {
                    radio.send_byte(byte);
                }
            }
        }
    }
}
