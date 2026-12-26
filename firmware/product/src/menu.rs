//! The settings, on the box itself: a long press on the light button opens them.
//!
//! Minus and plus choose or change, light or play go in and on, power leaves.

use display::Color;

use crate::clock::{SLEEPS, Time};

/// Left alone for this long, the menu closes.
const PATIENCE: u32 = 15_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Brightness,
    Sound,
    Lamp,
    Sleep,
    Alarm,
    Clock,
    Unit,
}

impl Item {
    pub const ALL: [Self; 7] =
        [Self::Brightness, Self::Sound, Self::Lamp, Self::Sleep, Self::Alarm, Self::Clock, Self::Unit];

    fn fields(self) -> u8 {
        match self {
            Self::Alarm | Self::Clock => 3,
            _ => 1,
        }
    }
}

/// What the menu changes, all of it at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Values {
    pub brightness: u8,
    pub sound: u8,
    pub lamp: Color,
    /// The place in `SLEEPS`.
    pub sleep: u8,
    pub alarm: crate::clock::Alarm,
    pub time: Option<Time>,
    pub has_12_hours: bool,
    pub is_fahrenheit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Menu {
    pub item: Item,
    /// The field being changed, or nothing while an item is being chosen.
    pub field: Option<u8>,
    used: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Less,
    More,
    Enter,
}

impl Menu {
    pub const fn new(now: u32) -> Self {
        Self { item: Item::Brightness, field: None, used: now }
    }

    pub fn is_forgotten(&self, now: u32) -> bool {
        now.wrapping_sub(self.used) > PATIENCE
    }

    pub fn press(&mut self, key: Key, values: &mut Values, now: u32) {
        self.used = now;
        match (key, self.field) {
            (Key::Enter, None) => self.field = Some(0),
            (Key::Enter, Some(field)) => self.field = Some(field + 1).filter(|next| *next < self.item.fields()),
            (_, None) => {
                let i = Item::ALL.iter().position(|item| *item == self.item).unwrap_or(0);
                self.item = Item::ALL[usize::from(turn(i as u8, Item::ALL.len() as u8, key))];
            }
            (_, Some(field)) => change(self.item, field, key, values),
        }
    }
}

/// The next or the previous of `count` choices, in a ring.
fn turn(value: u8, count: u8, key: Key) -> u8 {
    (value + if key == Key::More { 1 } else { count - 1 }) % count
}

fn change(item: Item, field: u8, key: Key, values: &mut Values) {
    match (item, field) {
        (Item::Brightness, _) => {
            values.brightness = if key == Key::More { values.brightness + 1 } else { values.brightness - 1 }.clamp(1, 7);
        }
        (Item::Sound, _) => values.sound = u8::from(values.sound == 0),
        // Not black: that would be no lamp.
        (Item::Lamp, _) => {
            let color = turn(values.lamp as u8 - 1, 7, key) + 1;
            values.lamp = Color::from_bits(color).unwrap_or(Color::White);
        }
        (Item::Sleep, _) => values.sleep = turn(values.sleep, SLEEPS.len() as u8, key),
        (Item::Alarm, 0) => values.alarm.is_on = !values.alarm.is_on,
        (Item::Alarm, 1) => values.alarm.hour = turn(values.alarm.hour, 24, key),
        (Item::Alarm, _) => values.alarm.minute = turn(values.alarm.minute, 60, key),
        (Item::Clock, 0 | 1) => {
            let mut time = values.time.unwrap_or(Time { hour: 12, minute: 0, second: 0 });
            if field == 0 {
                time.hour = turn(time.hour, 24, key);
            } else {
                time.minute = turn(time.minute, 60, key);
            }
            time.second = 0;
            values.time = Some(time);
        }
        (Item::Clock, _) => values.has_12_hours = !values.has_12_hours,
        (Item::Unit, _) => values.is_fahrenheit = !values.is_fahrenheit,
    }
}

/// A button held down goes on by itself: a minute is 60 presses away otherwise.
#[derive(Clone, Copy, Default)]
pub struct Repeat {
    held: Option<(Key, u32)>,
}

impl Repeat {
    pub const fn new() -> Self {
        Self { held: None }
    }

    const FIRST: u32 = 500;
    const NEXT: u32 = 110;

    pub fn update(&mut self, held: Option<Key>, now: u32) -> Option<Key> {
        match (held, self.held) {
            (Some(key), Some((last, due))) if key == last => {
                if now.wrapping_sub(due) >= u32::MAX / 2 {
                    return None;
                }
                self.held = Some((key, now.wrapping_add(Self::NEXT)));
            }
            (Some(key), _) => self.held = Some((key, now.wrapping_add(Self::FIRST))),
            (None, _) => self.held = None,
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUES: Values = Values {
        brightness: 7,
        sound: 0,
        lamp: Color::White,
        sleep: 0,
        alarm: crate::clock::Alarm { is_on: false, hour: 0, minute: 0, scene: 0 },
        time: None,
        has_12_hours: false,
        is_fahrenheit: false,
    };

    fn after(keys: &[Key]) -> (Menu, Values) {
        let (mut menu, mut values) = (Menu::new(0), VALUES);
        for key in keys {
            menu.press(*key, &mut values, 0);
        }
        (menu, values)
    }

    #[test]
    fn an_alarm_is_set_in_a_few_presses() {
        use Key::{Enter, Less, More};
        let (menu, values) = after(&[More, More, More, More, Enter, More, Enter, More, More, Enter, Less, Enter]);
        assert_eq!(values.alarm, crate::clock::Alarm { is_on: true, hour: 2, minute: 59, scene: 0 });
        assert_eq!((menu.item, menu.field), (Item::Alarm, None));
    }

    #[test]
    fn every_value_stays_in_its_bounds() {
        for item in 0..Item::ALL.len() {
            for key in [Key::Less, Key::More] {
                let mut keys = vec![Key::More; item];
                for _ in 0..3 {
                    keys.push(Key::Enter);
                    keys.extend([key; 130]);
                }
                let (_, values) = after(&keys);
                assert!((1..=7).contains(&values.brightness) && values.sound < 2 && values.lamp != Color::Black);
                assert!(usize::from(values.sleep) < SLEEPS.len());
                assert!(values.alarm.hour < 24 && values.alarm.minute < 60);
            }
        }
    }

    #[test]
    fn a_held_button_repeats() {
        let mut repeat = Repeat::default();
        let count = (0..1_600).step_by(10).filter(|now| repeat.update(Some(Key::More), *now).is_some()).count();
        assert_eq!(count, 11);
        assert_eq!(repeat.update(None, 1_600), None);
        assert_eq!(repeat.update(Some(Key::Less), 1_610), Some(Key::Less));
    }
}
