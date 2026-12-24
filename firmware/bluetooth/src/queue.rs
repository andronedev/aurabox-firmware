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

    /// Copies the next packet out; a packet larger than `out` is dropped.
    pub fn pop(&mut self, out: &mut [u8]) -> Option<usize> {
        if self.used == 0 {
            return None;
        }
        let at = |i: usize| self.bytes[(self.start + i) % N];
        let length = usize::from(u16::from_le_bytes([at(0), at(1)]));
        let fits = length <= out.len();
        if fits {
            for (i, byte) in out[..length].iter_mut().enumerate() {
                *byte = at(2 + i);
            }
        }
        self.start = (self.start + 2 + length) % N;
        self.used -= 2 + length;
        fits.then_some(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_out_whole_and_in_order() {
        let mut queue = Queue::<16>::new();
        let mut out = [0; 16];
        for round in 0..50u8 {
            assert!(queue.push(4, [round, 1, 2, 3]));
            assert!(queue.push(2, [round, 9]));
            assert!(!queue.push(8, [0; 8]), "no room left for this one");
            assert_eq!(queue.pop(&mut out), Some(4));
            assert_eq!(out[..4], [round, 1, 2, 3]);
            assert_eq!(queue.pop(&mut out), Some(2));
            assert_eq!(out[..2], [round, 9]);
            assert_eq!(queue.pop(&mut out), None);
        }
    }
}
