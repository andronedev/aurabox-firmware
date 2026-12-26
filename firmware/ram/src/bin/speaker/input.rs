//! The 3.5 mm input, played as the music of a phone is.

use board::recorder::{self, Source, TAKEN};
use board::sound::Rate;
use board::time;
use player::Player;

use crate::log::{Note, note};
use crate::output::Output;

const RATE: Rate = Rate::Cd;
/// The waiting line of the player, in milliseconds: the time of the longest work of the program.
const LINE: u32 = 20;
/// The input settles in this time, as in the original firmware.
const SETTLE: u32 = 300;

pub struct Input {
    since: Option<u32>,
}

impl Input {
    pub const fn new() -> Self {
        Self { since: None }
    }

    pub fn is_open(&self) -> bool {
        self.since.is_some()
    }

    /// To call as long as it is heard. The sound has to be open.
    pub fn play(&mut self, output: &mut Output, player: &mut Player) {
        let since = *self.since.get_or_insert_with(|| {
            output.set_rate(RATE);
            player.start_raw(recorder::open(Source::Input), LINE, RATE.hertz());
            note(Note::Input, 1);
            time::now()
        });
        let is_settled = time::now().wrapping_sub(since) > SETTLE;
        let mut bytes = [0; 2 * TAKEN];
        while recorder::take(&mut bytes) {
            if is_settled {
                player.receive_raw(&bytes);
            }
        }
    }

    pub fn close(&mut self, player: &mut Player) {
        if self.since.take().is_some() {
            recorder::close();
            player.stop();
            note(Note::Input, 0);
        }
    }
}
