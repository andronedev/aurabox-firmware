//! Tells a short press from a long one.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Known at release, since a longer press means something else.
    Short,
    /// Known while the button is still held.
    Long,
}

const LONG: u32 = 1_000;

#[derive(Clone, Copy, Default)]
struct Hold {
    since: u32,
    is_held: bool,
    is_done: bool,
}

/// `N` buttons, one bit each, already free of bounces.
pub struct Presses<const N: usize> {
    holds: [Hold; N],
    has_started: bool,
}

impl<const N: usize> Default for Presses<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Presses<N> {
    pub const fn new() -> Self {
        Self { holds: [Hold { since: 0, is_held: false, is_done: false }; N], has_started: false }
    }

    /// The buttons held now did what they had to: nothing more comes from them.
    pub fn forget(&mut self) {
        self.has_started = false;
    }

    /// Buttons held together mean something else, and count for nothing here. Nor does
    /// the one that switched the box on, until it is released.
    pub fn update(&mut self, held: u8, now: u32) -> Option<(usize, Press)> {
        let mut found = None;
        let is_together = held.count_ones() > 1;
        let is_first = !core::mem::replace(&mut self.has_started, true);
        for (i, hold) in self.holds.iter_mut().enumerate() {
            let is_held = held >> i & 1 == 1;
            match (hold.is_held, is_held) {
                (false, true) => *hold = Hold { since: now, is_held, is_done: false },
                (true, true) if !hold.is_done && now.wrapping_sub(hold.since) >= LONG => {
                    hold.is_done = true;
                    found = Some((i, Press::Long));
                }
                (true, false) => {
                    hold.is_held = false;
                    if !hold.is_done {
                        found = Some((i, Press::Short));
                    }
                }
                _ => {}
            }
            hold.is_done |= (is_together || is_first) && is_held;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_held_together_are_no_presses() {
        let mut presses = Presses::<5>::new();
        let held = |now| if now < 100 { 0b01 } else if now < 2_000 { 0b11 } else { 0b10 };
        assert!((0..4_000).step_by(10).all(|now| presses.update(if now < 3_000 { held(now) } else { 0 }, now).is_none()));
    }

    #[test]
    fn the_press_that_switches_on_does_nothing_more() {
        let mut presses = Presses::<5>::new();
        assert!((0..3_000).step_by(10).all(|now| presses.update((now < 2_000).into(), now).is_none()));
        assert_eq!(presses.update(1, 3_000), None);
        assert_eq!(presses.update(0, 3_100), Some((0, Press::Short)));
    }

    #[test]
    fn a_long_press_counts_once_and_never_as_a_short_one() {
        let mut presses = Presses::<5>::new();
        let mut seen = Vec::new();
        for now in (0..4_000).step_by(10) {
            let held = if now == 0 { 0 } else if now < 200 { 0b10 } else if (1_000..3_000).contains(&now) { 0b1 } else { 0 };
            seen.extend(presses.update(held, now).map(|press| (now, press)));
        }
        assert_eq!(seen, [(200, (1, Press::Short)), (2_000, (0, Press::Long))]);
    }
}
