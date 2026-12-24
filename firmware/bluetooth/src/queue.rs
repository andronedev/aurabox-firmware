//! Packets waiting for the radio.

/// A ring of packets, each stored after its length.
pub struct Queue<const N: usize> {
    bytes: [u8; N],
    start: usize,
    used: usize,
}

impl<const N: usize> Queue<N> {
    pub const fn new() -> Self {
        Self { bytes: [0; N], start: 0, used: 0 }
    }

    pub fn clear(&mut self) {
        self.used = 0;
    }

    pub fn room(&self) -> usize {
        (N - self.used).saturating_sub(2)
    }

    /// Adds one packet of `length` bytes, or nothing if it does not fit.
    pub fn push(&mut self, length: usize, bytes: impl IntoIterator<Item = u8>) -> bool {
        if length > self.room() || length > usize::from(u16::MAX) {
            return false;
        }
        for byte in (length as u16).to_le_bytes().into_iter().chain(bytes.into_iter().take(length)) {
            self.bytes[(self.start + self.used) % N] = byte;
            self.used += 1;
        }
        true
    }

    fn number(&self, place: usize) -> u16 {
        let at = |i: usize| self.bytes[(self.start + i) % N];
        u16::from_le_bytes([at(place), at(place + 1)])
    }

    /// The number the next packet starts with.
    pub fn front(&self) -> Option<u16> {
        (self.used > 0).then(|| self.number(2))
    }

    /// Takes the next packet out, byte by byte.
    pub fn pop(&mut self, mut take: impl FnMut(u8)) {
        if self.used == 0 {
            return;
        }
        let length = usize::from(self.number(0));
        for i in 0..length {
            take(self.bytes[(self.start + 2 + i) % N]);
        }
        self.start = (self.start + 2 + length) % N;
        self.used -= 2 + length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_out_whole_and_in_order() {
        let mut queue = Queue::<16>::new();
        let pop = |queue: &mut Queue<16>| {
            let mut out = Vec::new();
            queue.pop(|byte| out.push(byte));
            out
        };
        for round in 0..50u8 {
            assert!(queue.push(4, [round, 1, 2, 3]));
            assert!(queue.push(2, [round, 9]));
            assert!(!queue.push(8, [0; 8]), "no room left for this one");
            assert_eq!(queue.front(), Some(u16::from_le_bytes([round, 1])));
            assert_eq!(pop(&mut queue), [round, 1, 2, 3]);
            assert_eq!(pop(&mut queue), [round, 9]);
            assert_eq!((queue.front(), pop(&mut queue)), (None, vec![]));
        }
    }
}
