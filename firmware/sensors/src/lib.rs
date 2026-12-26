//! What the box's inputs mean: temperature, battery and buttons, without the
//! registers they are read from.
#![cfg_attr(not(test), no_std)]

/// The original firmware's straight line for the thermistor (`0x82D15C`), in tenths
/// of a degree. Reviewers found that firmware inaccurate: to calibrate.
pub fn celsius_tenths(thermistor_mv: u32) -> i32 {
    (234_380 - 100 * thermistor_mv as i32) / 277
}

pub const BATTERY_FULL: u32 = 6;

/// The original firmware's scale (`0x82DA3C`), from 0 to `BATTERY_FULL`.
pub fn battery_level(battery_mv: u32) -> u32 {
    match battery_mv {
        ..3_600 => 0,
        3_920.. => BATTERY_FULL,
        mv => (mv - 3_574) * 6 / 320,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Power,
    Play,
    Minus,
    Plus,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub key: Key,
    pub gpio: u8,
    /// The level of the pin while the button is held.
    pub pressed: bool,
}

/// From left to right on the case.
pub const BUTTONS: [Button; 5] = [
    Button { key: Key::Power, gpio: 20, pressed: true },
    Button { key: Key::Play, gpio: 16, pressed: false },
    Button { key: Key::Minus, gpio: 0, pressed: false },
    Button { key: Key::Plus, gpio: 15, pressed: false },
    Button { key: Key::Light, gpio: 2, pressed: true },
];

/// Ignores the bounces of the contacts. One bit per button, in the order of `BUTTONS`.
#[derive(Default)]
pub struct Debounce {
    held: u8,
    candidate: u8,
    samples: u8,
}

impl Debounce {
    const SAMPLES: u8 = 3;

    pub const fn new() -> Self {
        Self { held: 0, candidate: 0, samples: 0 }
    }

    /// To call at a steady pace. Returns the buttons that have just been pressed.
    pub fn update(&mut self, raw: u8) -> u8 {
        if raw != self.candidate {
            self.candidate = raw;
            self.samples = 0;
        }
        self.samples = (self.samples + 1).min(Self::SAMPLES);
        if self.samples < Self::SAMPLES {
            return 0;
        }
        let new = raw & !self.held;
        self.held = raw;
        new
    }

    pub fn held(&self) -> u8 {
        self.held
    }

    /// Whether `held` is what the buttons are now, which takes a moment after the start.
    pub fn is_settled(&self) -> bool {
        self.samples == Self::SAMPLES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temperature_follows_the_original_line() {
        // Its own formula, in whole degrees: (23438 - 10 mV) / 277.
        for mv in [1_000, 1_500, 1_650, 1_800, 2_300] {
            assert_eq!(celsius_tenths(mv) / 10, (23_438 - 10 * mv as i32) / 277);
        }
        assert_eq!(celsius_tenths(1_650), 250);
        assert!(celsius_tenths(2_500) < 0);
    }

    #[test]
    fn battery_levels_match_the_original_thresholds() {
        assert_eq!([3_000, 3_599, 3_600, 3_760, 3_919, 3_920, 4_200].map(battery_level), [0, 0, 0, 3, 6, 6, 6]);
    }

    #[test]
    fn a_press_counts_once_and_bounces_do_not() {
        let mut buttons = Debounce::default();
        let samples = [0, 1, 0, 1, 1, 1, 1, 1, 0, 1, 0, 0, 0, 0, 0b10, 0b10, 0b10];
        let presses: Vec<u8> = samples.into_iter().map(|raw| buttons.update(raw)).filter(|new| *new != 0).collect();
        assert_eq!(presses, [1, 0b10]);
        assert_eq!(buttons.held(), 0b10);
    }
}
