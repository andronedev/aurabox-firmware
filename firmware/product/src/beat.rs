//! Finds the tempo of the music and beats with it, on time even when a drum is missing.
//!
//! The hits of the last seconds are compared with themselves some pictures later: the delay
//! that matches best is the length of a beat. A clock then turns at this pace, and is put right
//! by where in the beat the hits fall.

/// Lengths of a beat that are looked for, in pictures of 40 ms: from 75 to 187 a minute.
const SHORTEST: usize = 8;
/// How likely each length is, out of 256: around 125 a minute, rather than its half or double.
const LIKELY: [u32; 13] = [180, 215, 239, 252, 256, 253, 243, 230, 215, 198, 180, 163, 147];
/// Delays compared: three beats or more make the length exact.
const DELAYS: usize = 64;
/// Parts of a beat, to see where the hits fall.
const PARTS: usize = 12;
/// Pictures before the clock is trusted.
const LEARNING: u32 = 50;
const WHOLE: i32 = 1 << 16;

pub struct Follower {
    /// The last hits, the newest at `newest`.
    hits: [u8; DELAYS],
    newest: usize,
    likeness: [u32; DELAYS],
    /// What the hits are over a picture or not, in 16ths.
    usual: u32,
    /// The length of a beat in whole pictures, then in 256ths of a picture.
    beat: usize,
    length: u32,
    /// Where the clock is in the beat, out of `WHOLE`; below zero when it waits for the hits.
    phase: i32,
    parts: [u32; PARTS],
    age: u32,
}

impl Follower {
    pub const fn new() -> Self {
        Self {
            hits: [0; DELAYS],
            newest: 0,
            likeness: [0; DELAYS],
            usual: 0,
            beat: 12,
            length: 12 * 256,
            phase: 0,
            parts: [0; PARTS],
            age: 0,
        }
    }

    /// To call for each picture, with how much the sound has just risen. Returns whether a beat
    /// falls now.
    pub fn follow(&mut self, rise: u32) -> bool {
        let rise = rise.min(1_000);
        self.usual = self.usual + rise - self.usual / 16;
        let hit = (rise.saturating_sub(self.usual / 16) / 4).min(255);
        self.newest = (self.newest + 1) % DELAYS;
        self.hits[self.newest] = hit as u8;
        for (delay, likeness) in self.likeness.iter_mut().enumerate() {
            let before = u32::from(self.hits[(self.newest + DELAYS - delay) % DELAYS]);
            *likeness = *likeness - *likeness / 128 + hit * before;
        }
        self.age = (self.age + 1).min(LEARNING);

        self.find_length();
        self.phase += (WHOLE << 8) / self.length as i32;
        let is_beat = self.phase >= WHOLE;
        if is_beat {
            self.phase -= WHOLE;
            self.set_right();
        }
        self.parts[(self.phase * PARTS as i32 / WHOLE).max(0) as usize % PARTS] += hit;
        // Without a pace, a beat would only disturb.
        is_beat && self.age == LEARNING && self.likeness[self.beat] > self.likeness[0] / 8
    }

    fn find_length(&mut self) {
        let mut best = 0;
        let old = self.beat;
        for (i, likely) in LIKELY.iter().enumerate() {
            let beat = SHORTEST + i;
            let twice = self.summit(2 * beat, 1).1;
            let four = if 4 * beat + 2 < DELAYS { self.summit(4 * beat, 2).1 } else { twice };
            let mut score = ((self.likeness[beat] >> 4) + twice / 2 + four / 2) * likely;
            // Not from one to the other when two are as good.
            if beat.abs_diff(old) <= 1 {
                score += score / 4;
            }
            if score > best {
                (best, self.beat) = (score, beat);
            }
        }
        // Several beats at once give it more exactly, and so does the shape of the summit.
        let count = ((DELAYS - 2) / (self.beat + 1)).min(4);
        let (summit, top) = self.summit(count * self.beat, count);
        let [before, top, after] = [self.likeness[summit - 1] >> 4, top, self.likeness[summit + 1] >> 4].map(|part| part as i32);
        let shift = ((after - before) * 128 / (2 * top - before - after).max(1)).clamp(-128, 128);
        let change = (summit as i32 * 256 + shift) / count as i32 - self.length as i32;
        // Smoothly, unless it is another tempo.
        self.length = self.length.wrapping_add_signed(if change.abs() < 256 { change / 8 } else { change });
    }

    /// The delay that matches best around one, and how well.
    #[inline(never)]
    fn summit(&self, middle: usize, reach: usize) -> (usize, u32) {
        let mut best = (middle, 0);
        for delay in middle - reach..=middle + reach {
            if self.likeness[delay] >> 4 > best.1 {
                best = (delay, self.likeness[delay] >> 4);
            }
        }
        best
    }

    /// Moves the clock towards the part of the beat where most hits fall.
    fn set_right(&mut self) {
        let part = |i: usize| 2 * self.parts[i % PARTS] + self.parts[(i + 1) % PARTS] + self.parts[(i + PARTS - 1) % PARTS];
        let best = (0..PARTS).max_by_key(|i| part(*i)).unwrap_or(0) as i32;
        let late = if best <= PARTS as i32 / 2 { best } else { best - PARTS as i32 };
        if late.abs() >= 3 {
            // Far away: there at once, and what was seen of the beat with it.
            self.phase -= late * WHOLE / PARTS as i32;
            self.parts.rotate_left(best as usize);
        } else {
            self.phase -= late * WHOLE / PARTS as i32 / 2;
        }
        for part in &mut self.parts {
            *part -= *part / 7;
        }
    }
}
