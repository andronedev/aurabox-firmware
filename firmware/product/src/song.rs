//! What the phone tells of the track that plays: how far it is, and its names, which go by. With
//! phone calls there is no memory left for the names.

#[cfg(not(feature = "calls"))]
use display::{Canvas, Color, SIZE, text::Line};

#[cfg(not(feature = "calls"))]
/// One more column of a name, in milliseconds.
const COLUMN: u32 = 80;
#[cfg(not(feature = "calls"))]
/// Letters of the title; the artist has the rest of the line.
const TITLE: usize = 40;
#[cfg(not(feature = "calls"))]
/// Every so often the names go by again.
const AGAIN: u32 = 30_000;
/// The phone is asked this often: someone may have moved in the track.
const ASK: u32 = 5_000;
/// After a change, the time the phone needs to know the names itself.
const ASK_SOON: u32 = 300;

pub struct Song {
    #[cfg(not(feature = "calls"))]
    /// The title, then the artist, which begins at the letter `artist`.
    names: Line,
    #[cfg(not(feature = "calls"))]
    artist: usize,
    /// In milliseconds, and the position as it was at `since`.
    length: Option<u32>,
    position: Option<u32>,
    since: u32,
    is_playing: bool,
    #[cfg(not(feature = "calls"))]
    /// When the names started to go by.
    named: Option<u32>,
    ask_at: u32,
}

/// How far the track is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub seconds: u32,
    /// Out of 20, when the phone knows the length.
    pub done: Option<u32>,
}

impl Song {
    pub const fn new() -> Self {
        Self {
            #[cfg(not(feature = "calls"))]
            names: Line::EMPTY,
            #[cfg(not(feature = "calls"))]
            artist: 0,
            length: None,
            position: None,
            since: 0,
            is_playing: false,
            #[cfg(not(feature = "calls"))]
            named: None,
            ask_at: 0,
        }
    }

    /// Another device is heard, or none.
    pub fn forget(&mut self, now: u32) {
        *self = Self { ask_at: now, ..Self::new() };
    }

    pub fn ask_soon(&mut self, now: u32) {
        self.ask_at = now.wrapping_add(ASK_SOON);
    }

    /// Whether it is time to ask the phone.
    pub fn has_to_ask(&mut self, now: u32) -> bool {
        let is_time = now.wrapping_sub(self.ask_at) < u32::MAX / 2;
        if is_time {
            self.ask_at = now.wrapping_add(ASK);
        }
        is_time
    }

    #[cfg(not(feature = "calls"))]
    pub fn set_names(&mut self, title: &[u8], artist: &[u8], now: u32) {
        let mut names = Line::EMPTY;
        names.add(title, TITLE);
        let turn = names.len();
        if turn > 0 {
            names.add(artist, usize::MAX);
        }
        if names != self.names {
            (self.names, self.artist) = (names, turn);
            self.named = (turn > 0).then_some(now);
        }
    }

    pub fn set_position(&mut self, length: Option<u32>, position: Option<u32>, is_playing: bool, now: u32) {
        self.length = length.filter(|length| *length > 0);
        (self.position, self.since, self.is_playing) = (position, now, is_playing);
    }

    pub fn set_playing(&mut self, is_playing: bool, now: u32) {
        (self.position, self.since) = (self.position_at(now), now);
        self.is_playing = is_playing;
    }

    fn position_at(&self, now: u32) -> Option<u32> {
        let gone = if self.is_playing { now.wrapping_sub(self.since) } else { 0 };
        Some(self.position?.saturating_add(gone).min(self.length.unwrap_or(u32::MAX)))
    }

    pub fn progress(&self, now: u32) -> Option<Progress> {
        let position = self.position_at(now)?;
        // In seconds: twenty times a long mix in milliseconds would not fit.
        let done = self.length.map(|length| (position / 1_000 * 20 / (length / 1_000).max(1)).min(20));
        Some(Progress { seconds: position / 1_000, done })
    }

    #[cfg(not(feature = "calls"))]
    /// The names going by, while they do; then again now and then if `is_repeated`.
    pub fn names(&mut self, is_repeated: bool, now: u32) -> Option<Canvas> {
        let since = self.named?;
        let age = now.wrapping_sub(since);
        let left = SIZE as i32 - (age / COLUMN).min(1_000) as i32;
        let mut canvas = Canvas::from_fn(|_, _| Color::Black);
        if self.names.draw(&mut canvas, left, 1, self.artist, [Color::White, Color::Cyan]) < 0 {
            if is_repeated && age > AGAIN {
                self.named = Some(now);
            }
            return None;
        }
        if let Some(done) = self.progress(now).and_then(|progress| progress.done) {
            for x in 0..SIZE {
                canvas.set(x, 9, if x < (done / 2) as usize { Color::Magenta } else { Color::Blue });
            }
        }
        Some(canvas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_goes_on_between_two_answers_and_stops_with_the_music() {
        let mut song = Song::new();
        assert_eq!(song.progress(0), None);
        song.set_position(Some(200_000), Some(60_000), true, 1_000);
        assert_eq!(song.progress(41_000), Some(Progress { seconds: 100, done: Some(10) }));
        song.set_playing(false, 41_000);
        assert_eq!(song.progress(90_000), Some(Progress { seconds: 100, done: Some(10) }));
        song.set_playing(true, 90_000);
        // Never after the end, nor wrong for a mix of ten hours.
        assert_eq!(song.progress(900_000), Some(Progress { seconds: 200, done: Some(20) }));
        song.set_position(Some(36_000_000), Some(18_000_000), true, 0);
        assert_eq!(song.progress(0), Some(Progress { seconds: 18_000, done: Some(10) }));
        song.set_position(None, Some(5_000), true, 0);
        assert_eq!(song.progress(0), Some(Progress { seconds: 5, done: None }));
    }

    #[cfg(not(feature = "calls"))]
    #[test]
    fn names_go_by_once_for_each_track_and_again_only_where_asked() {
        let mut song = Song::new();
        assert_eq!(song.names(true, 0), None);
        song.set_names(b"One", b"Two", 0);
        assert!(song.names(false, 1_000).is_some());
        song.set_names(b"One", b"Two", 1_500);
        assert_eq!(song.names(false, 8_000), None);
        assert_eq!(song.names(false, 40_000), None);
        assert_eq!(song.names(true, 40_000), None);
        assert!(song.names(true, 40_100).is_some());
        song.set_names("愛".as_bytes(), b"", 50_000);
        assert_eq!(song.names(true, 50_100), None);
    }
}
