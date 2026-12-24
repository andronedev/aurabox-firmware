//! Hides the packets the radio link has lost: a hole in the sound clicks at both ends.

use crate::fixed::saturate16;

/// In samples: 6 ms at 44.1 kHz.
const FADE: usize = 256;
const PLAYED: usize = 2 * FADE;

/// Everything played goes through here. A loss is filled with the last samples, backwards so that
/// they follow on from themselves, down to silence. What comes next fades in, over them if they last.
pub struct Concealment {
    /// The last samples, in a ring.
    played: [i16; PLAYED],
    next: usize,
    /// The next sample to play backwards, and how many are left.
    echo: usize,
    echo_left: usize,
    /// The level of what is received, up to `FADE`.
    level: usize,
    losing: bool,
}

impl Concealment {
    pub const fn new() -> Self {
        Self { played: [0; PLAYED], next: 0, echo: 0, echo_left: 0, level: 0, losing: false }
    }

    /// Fades a decoded block in, if it is the first one or comes after a loss.
    pub fn received(&mut self, block: &mut [i16]) {
        self.losing = false;
        self.play(block, 1);
    }

    /// Fills a block that has not been received or decoded.
    pub fn lost(&mut self, block: &mut [i16]) {
        if !self.losing {
            self.losing = true;
            self.echo = self.next + PLAYED - 1;
            self.echo_left = FADE;
            self.level = 0;
        }
        block.fill(0);
        self.play(block, 0);
    }

    fn play(&mut self, block: &mut [i16], rise: usize) {
        for sample in block {
            if self.level < FADE || self.echo_left > 0 {
                self.level = (self.level + rise).min(FADE);
                let echo = self.played[self.echo % PLAYED] as i32 * self.echo_left as i32;
                *sample = saturate16((*sample as i32 * self.level as i32 + echo) / FADE as i32);
                self.echo = self.echo.wrapping_sub(1);
                self.echo_left = self.echo_left.saturating_sub(1);
            }
            self.played[self.next % PLAYED] = *sample;
            self.next = (self.next + 1) % PLAYED;
        }
    }
}

impl Default for Concealment {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize) -> i16 {
        ((n as f64 * 0.05).sin() * 30_000.0) as i16
    }

    /// Plays blocks of a sine, some of them lost, after a first one that fades in.
    fn play(blocks: &[(usize, bool)]) -> Vec<i16> {
        let (mut concealment, mut out) = (Concealment::new(), vec![]);
        for (length, received) in [(1024, true)].iter().chain(blocks) {
            let mut block: Vec<i16> = (out.len()..out.len() + length).map(sine).collect();
            if *received {
                concealment.received(&mut block)
            } else {
                concealment.lost(&mut block)
            }
            out.extend(block);
        }
        out
    }

    #[test]
    fn nothing_changes_without_a_loss() {
        let out = play(&[(1024, true), (128, true)]);
        assert!((FADE..out.len()).all(|n| out[n] == sine(n)));
    }

    #[test]
    fn a_loss_fades_out_then_in() {
        let out = play(&[(1024, false), (1024, true)]);
        assert!(out[1024 + FADE..2048].iter().all(|sample| *sample == 0));
        assert!((2048 + FADE..3072).all(|n| out[n] == sine(n)));
    }

    #[test]
    fn no_loss_clicks() {
        // The sine itself moves by 1500 between two samples.
        for lost in [1, 64, 128, 256, 500, 1024] {
            for received in [1, 64, 300, 1024] {
                let out = play(&[(lost, false), (received, true), (lost, false), (lost, false), (1024, true)]);
                let largest = out.windows(2).map(|pair| (pair[1] as i32 - pair[0] as i32).abs()).max();
                assert!(largest < Some(1_800), "{lost} lost, {received} received: {largest:?}");
            }
        }
    }
}
