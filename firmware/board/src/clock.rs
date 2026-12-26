//! The clock that goes on while the box is off, and the alarm that starts it.

use crate::registers::{clear, modify, read, set};

const BUS: usize = 0x40_0020;
const VALUE: usize = 0x40_0024;
const EVENTS: usize = 0x40_004C;
const READY: u32 = 1 << 22;
const ALARM_RINGS: u32 = 1 << 7;

const TIME: u32 = 0;
const ALARM: u32 = 3;
pub(crate) const CONTROL: u32 = 7;
/// Of the control register.
const CLEAR_ALARM: u32 = 1;
const APPLY: u32 = 1 << 3;
const LATCH: u32 = 1 << 4;
const IS_ON: u32 = 1 << 13;

/// As the chip counts it: the year without its century, the weekday from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: u8,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Moment {
    /// The next time it is this hour and minute.
    pub fn next(mut self, hour: u8, minute: u8) -> Self {
        if (hour, minute) <= (self.hour, self.minute) {
            let days = match self.month {
                2 if self.year.is_multiple_of(4) => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            self.weekday = (self.weekday + 1) % 7;
            self.day += 1;
            if self.day > days {
                (self.day, self.month) = (1, self.month + 1);
            }
            if self.month > 12 {
                (self.month, self.year) = (1, self.year + 1);
            }
        }
        (self.hour, self.minute, self.second) = (hour, minute, 0);
        self
    }
}

/// Never waits for ever.
fn wait() {
    let mut tries = 1_000_000;
    while read(EVENTS) & READY == 0 && tries > 0 {
        tries -= 1;
    }
}

pub(crate) fn get(register: u32) -> u32 {
    wait();
    modify(BUS, 0x3F_C000, register << 14 | 0x022A_0000);
    wait();
    let value = read(VALUE) & 0x3FFF;
    clear(BUS, 0x0200_0000);
    value
}

pub(crate) fn put(register: u32, value: u32) {
    wait();
    modify(BUS, 0x3F_FFFF, register << 14 | value | 0x0228_0000);
    wait();
    clear(BUS, 0x0200_0000);
}

fn pack(moment: &Moment) -> [u32; 3] {
    let Moment { year, month, day, weekday, hour, minute, second } = *moment;
    [
        u32::from(minute) << 6 | u32::from(second),
        u32::from(weekday) << 10 | u32::from(day) << 5 | u32::from(hour),
        u32::from(year) << 4 | u32::from(month),
    ]
}

/// Nothing when it was never set: it then starts long before this firmware.
pub fn now() -> Option<Moment> {
    put(CONTROL, get(CONTROL) | LATCH);
    let [low, middle, high] = [0, 1, 2].map(|i| get(TIME + i));
    let moment = Moment {
        year: (high >> 4 & 0x7F) as u8,
        month: (high & 0xF) as u8,
        day: (middle >> 5 & 0x1F) as u8,
        weekday: (middle >> 10 & 7) as u8,
        hour: (middle & 0x1F) as u8,
        minute: (low >> 6 & 0x3F) as u8,
        second: (low & 0x3F) as u8,
    };
    let is_set = moment.year >= 24 && moment.hour < 24 && moment.minute < 60 && moment.second < 60;
    is_set.then_some(moment)
}

pub fn set_now(moment: &Moment) {
    for (i, value) in (0..).zip(pack(moment)) {
        put(TIME + i, value);
    }
    put(CONTROL, get(CONTROL) | APPLY);
    let mut tries = 1_000;
    while get(CONTROL) & APPLY != 0 && tries > 0 {
        tries -= 1;
    }
}

/// Starts the box at this moment, even from off.
pub fn set_alarm(moment: &Moment) {
    for (i, value) in (0..).zip(pack(moment)) {
        put(ALARM + i, value | IS_ON);
    }
    set(EVENTS, ALARM_RINGS);
}

pub fn clear_alarm() {
    for i in 0..3 {
        put(ALARM + i, 0);
    }
    put(CONTROL, get(CONTROL) | CLEAR_ALARM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_alarm_is_today_or_the_day_after() {
        let evening = Moment { year: 27, month: 12, day: 31, weekday: 5, hour: 22, minute: 5, second: 9 };
        let next = evening.next(6, 59);
        assert_eq!((next.year, next.month, next.day, next.weekday), (28, 1, 1, 6));
        assert_eq!(evening.next(22, 6).day, 31);
        let leap = Moment { year: 28, month: 2, day: 28, ..evening };
        assert_eq!((leap.next(1, 0).month, leap.next(1, 0).day), (2, 29));
    }
}
