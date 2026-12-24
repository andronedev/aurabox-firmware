//! The serial link with the radio, without its registers: where new bytes are in the
//! receive buffer, and how packets follow each other (H4).

use core::ops::Range;

pub const BUFFER: usize = 128;
const WORDS: usize = BUFFER / 4;

/// What the port says of its reception at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reception {
    /// The line went quiet: the last word received may be incomplete.
    pub is_quiet: bool,
    /// The word that comes next, from 0 to 31.
    pub word: usize,
    /// Valid bytes of the last word, when the line went quiet.
    pub rest: usize,
}

/// The bytes that arrived since the word `last`, as two ranges of the buffer: it is a circle.
pub fn arrived(last: usize, now: Reception) -> (Range<usize>, Range<usize>) {
    let words = now.word.wrapping_sub(last) % WORDS;
    let length = match (words, now.is_quiet) {
        (0, _) => 0,
        // As the original driver reads it (0x803EC0).
        (_, true) => (words - 1) * 4 + now.rest,
        (_, false) => words * 4,
    };
    let start = last * 4;
    let end = start + length;
    if end <= BUFFER { (start..end, 0..0) } else { (start..BUFFER, 0..end - BUFFER) }
}

pub mod kind {
    pub const COMMAND: u8 = 1;
    pub const ACL: u8 = 2;
    pub const VOICE: u8 = 3;
    pub const EVENT: u8 = 4;
}

/// Puts packets together from the bytes of the link.
pub struct Framer<const N: usize> {
    packet: [u8; N],
    kind: u8,
    length: usize,
    /// Bytes skipped because they started no packet: the link lost its place.
    pub skipped: u32,
}

impl<const N: usize> Default for Framer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Framer<N> {
    pub const fn new() -> Self {
        Self { packet: [0; N], kind: 0, length: 0, skipped: 0 }
    }

    pub fn reset(&mut self) {
        self.kind = 0;
        self.length = 0;
    }

    /// Takes one byte; returns the packet it ends.
    #[inline]
    pub fn push(&mut self, byte: u8) -> Option<(u8, &[u8])> {
        if self.kind == 0 {
            match byte {
                kind::ACL | kind::VOICE | kind::EVENT => self.kind = byte,
                _ => self.skipped += 1,
            }
            return None;
        }
        self.packet[self.length] = byte;
        self.length += 1;
        let whole = match (self.kind, self.length) {
            (kind::EVENT, 2..) => 2 + usize::from(self.packet[1]),
            (kind::VOICE, 3..) => 3 + usize::from(self.packet[2]),
            (kind::ACL, 4..) => 4 + usize::from(u16::from_le_bytes([self.packet[2], self.packet[3]])),
            _ => return None,
        };
        if whole > N {
            self.skipped += self.length as u32;
            self.reset();
        } else if self.length == whole {
            let kind = core::mem::take(&mut self.kind);
            self.length = 0;
            return Some((kind, &self.packet[..whole]));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_bytes_are_found_all_around_the_buffer() {
        let quiet = |word, rest| Reception { is_quiet: true, word, rest };
        let busy = |word| Reception { is_quiet: false, word, rest: 0 };
        assert_eq!(arrived(0, quiet(2, 3)), (0..7, 0..0));
        assert_eq!(arrived(0, busy(2)), (0..8, 0..0));
        assert_eq!(arrived(5, busy(5)), (20..20, 0..0));
        assert_eq!(arrived(5, quiet(5, 2)), (20..20, 0..0));
        assert_eq!(arrived(30, busy(0)), (120..128, 0..0));
        assert_eq!(arrived(30, quiet(0, 1)), (120..125, 0..0));
        assert_eq!(arrived(30, quiet(3, 2)), (120..128, 0..10));
        assert_eq!(arrived(30, busy(3)), (120..128, 0..12));
        // An 8 byte answer after which the port adds an empty word.
        assert_eq!(arrived(2, quiet(5, 0)), (8..16, 0..0));
    }

    #[test]
    fn packets_are_cut_where_they_end() {
        let mut framer = Framer::<16>::new();
        let bytes = [
            0x55, 4, 0x0E, 4, 1, 3, 0x0C, 0, // noise, then an event
            2, 0x2A, 0x20, 3, 0, 7, 8, 9, // data
            4, 0x10, 0, // an event without content
            2, 0, 0, 0xFF, 0, // too long
            4, 0x10, 0,
        ];
        let mut found = Vec::new();
        for byte in bytes {
            if let Some((kind, packet)) = framer.push(byte) {
                found.push((kind, packet.to_vec()));
            }
        }
        let expected = [
            (4, vec![0x0E, 4, 1, 3, 0x0C, 0]),
            (2, vec![0x2A, 0x20, 3, 0, 7, 8, 9]),
            (4, vec![0x10, 0]),
            (4, vec![0x10, 0]),
        ];
        assert_eq!(found, expected);
        assert_eq!(framer.skipped, 5);
    }
}
