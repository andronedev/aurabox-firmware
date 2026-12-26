//! The time of day, the alarm and the sleep timer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

const DAY: u32 = 86_400;

impl Time {
    pub fn new(hour: u8, minute: u8, second: u8) -> Option<Self> {
        (hour < 24 && minute < 60 && second < 60).then_some(Self { hour, minute, second })
    }

    fn seconds(self) -> u32 {
        (u32::from(self.hour) * 60 + u32::from(self.minute)) * 60 + u32::from(self.second)
    }

    fn from_seconds(seconds: u32) -> Self {
        Self { hour: (seconds / 3_600 % 24) as u8, minute: (seconds / 60 % 60) as u8, second: (seconds % 60) as u8 }
    }
}

/// A day as its three numbers, the year without its century, and its place in the week
/// from Sunday, 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: u8,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
}

/// Rings once a day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alarm {
    pub is_on: bool,
    pub hour: u8,
    pub minute: u8,
    /// Of the original application, from 0 to 3. Kept for it.
    pub scene: u8,
}

/// Follows the milliseconds, which start again from 0 after 49 days: it never looks back
/// further than a second.
pub struct Clock {
    seconds: Option<u32>,
    since: u32,
}

impl Clock {
    pub const fn new() -> Self {
        Self { seconds: None, since: 0 }
    }

    pub fn set(&mut self, time: Time, now: u32) {
        (self.seconds, self.since) = (Some(time.seconds()), now);
    }

    pub fn time(&self) -> Option<Time> {
        self.seconds.map(Time::from_seconds)
    }

    /// Goes on by one second when there is one to go, and says so. The day stays unknown,
    /// but not the pace, until the time is set.
    pub fn step(&mut self, now: u32) -> bool {
        let is_due = now.wrapping_sub(self.since) >= 1_000;
        if is_due {
            self.since = self.since.wrapping_add(1_000);
            self.seconds = self.seconds.map(|seconds| (seconds + 1) % DAY);
        }
        is_due
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

/// The choices of the original application, in minutes. 0 is off.
pub const SLEEPS: [u8; 6] = [0, 10, 20, 30, 60, 90];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_goes_by_and_so_do_the_49_days_of_the_counter() {
        let mut clock = Clock::new();
        let start = u32::MAX - 5_000;
        clock.set(Time::new(23, 59, 58).unwrap(), start);
        let mut now = start;
        for _ in 0..100 {
            now = now.wrapping_add(100);
            while clock.step(now) {}
        }
        assert_eq!(clock.time(), Time::new(0, 0, 8));
        assert_eq!(Time::new(24, 0, 0), None);
    }
}
