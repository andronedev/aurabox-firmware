//! From the player to the amplifier.

use board::sound::{Rate, Sound};
use board::time;
use bluetooth::avdtp::Format;
use player::{Player, chime};

use crate::log::{Note, note};

pub struct Output {
    sound: Option<Sound>,
    rate: Rate,
    /// It failed: trying again and again would only click.
    is_broken: bool,
    /// Until when the amplifier stays on without music.
    rest: u32,
    is_loud: bool,
    /// The next sample of the start-up notes.
    chime: Option<u32>,
    /// How loud the alarm rings, and its next sample.
    ring: Option<(u32, u32)>,
}

/// The amplifier stays on for a while after the music: the last samples have to come out.
const REST: u32 = 400;

pub fn rate_for(format: Format) -> Rate {
    if format.sample_rate == 48_000 { Rate::Video } else { Rate::Cd }
}

impl Output {
    pub const fn new() -> Self {
        Self { sound: None, rate: Rate::Cd, is_broken: false, rest: 0, is_loud: false, chime: Some(0), ring: None }
    }

    pub fn open(&mut self) {
        if self.sound.is_some() || self.is_broken {
            return;
        }
        match Sound::open() {
            Ok(sound) => {
                note(Note::SoundOpened, sound.speed());
                self.sound = Some(sound);
                self.rate = Rate::Cd;
            }
            Err(_) => self.fail(1),
        }
    }

    fn fail(&mut self, place: u32) {
        note(Note::SoundFault, place);
        self.is_broken = true;
        self.is_loud = false;
        if let Some(sound) = self.sound.take() {
            _ = sound.close();
        }
    }

    pub fn close(&mut self) {
        self.chime = None;
        if let Some(sound) = self.sound.take() {
            self.is_loud = false;
            note(Note::SoundClosed, sound.close().is_ok().into());
        }
    }

    pub fn is_broken(&self) -> bool {
        self.is_broken
    }

    /// Blocks played, and those missing among them.
    pub fn counters(&self) -> (u32, u32) {
        self.sound.as_ref().map_or((0, 0), Sound::counters)
    }

    /// Before a stream at another rate.
    pub fn set_rate(&mut self, rate: Rate) {
        let Some(sound) = &self.sound else { return };
        if rate != self.rate {
            self.rate = rate;
            if sound.change_rate(rate).is_err() {
                self.fail(2);
            }
        }
    }

    /// From 1 to 4. It is heard over the music.
    pub fn set_ring(&mut self, level: Option<u32>) {
        self.ring = level.map(|level| (level, self.ring.map_or(0, |(_, place)| place)));
    }

    /// Gives the converter what it has room for, a little at a time.
    pub fn fill(&mut self, player: &mut Player) {
        const PIECE: usize = 128;
        const PIECES: usize = 4;
        let Some(sound) = &self.sound else { return };
        let now = time::now();
        let has_music = !player.is_stopped();
        if has_music {
            self.chime = None;
        }
        if has_music || self.chime.is_some() || self.ring.is_some() {
            self.rest = now.wrapping_add(REST);
        }
        let is_loud = self.rest.wrapping_sub(now) <= REST;
        if is_loud != self.is_loud {
            sound.set_amplifier(is_loud);
            self.is_loud = is_loud;
        }
        if !is_loud {
            return;
        }
        for _ in 0..PIECES {
            if sound.room() < PIECE {
                return;
            }
            let mut piece = [0; PIECE];
            match &mut self.chime {
                Some(place) => {
                    for sample in &mut piece {
                        *sample = chime::sample(*place).unwrap_or(0);
                        *place += 1;
                    }
                    if *place >= chime::LENGTH {
                        self.chime = None;
                    }
                }
                None => _ = player.pull(&mut piece),
            }
            if let Some((level, place)) = &mut self.ring {
                for sample in &mut piece {
                    *sample = sample.saturating_add(chime::ring(*place, *level));
                    *place += 1;
                }
            }
            sound.push(&piece);
        }
    }
}
