//! The waiting line of packets, still encoded: ten times smaller than sound.

const ROOM: usize = 14 * 1024;
const MOST: usize = 96;

#[derive(Clone, Copy)]
struct Packet {
    start: u16,
    length: u16,
    samples: u16,
}

/// Packets are never split over the end of the buffer, so that decoders read them in place.
pub struct Packets {
    bytes: [u8; ROOM],
    packets: [Packet; MOST],
    first: usize,
    count: usize,
    samples: u32,
}

impl Packets {
    pub const fn new() -> Self {
        Self {
            bytes: [0; ROOM],
            packets: [Packet { start: 0, length: 0, samples: 0 }; MOST],
            first: 0,
            count: 0,
            samples: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.samples = 0;
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    pub fn push(&mut self, bytes: &[u8], samples: u32) -> bool {
        let (Ok(length), Ok(samples_kept)) = (u16::try_from(bytes.len()), u16::try_from(samples)) else {
            return false;
        };
        let Some(start) = self.room_for(bytes.len()) else { return false };
        self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
        self.packets[(self.first + self.count) % MOST] =
            Packet { start: start as u16, length, samples: samples_kept };
        self.count += 1;
        self.samples += samples;
        true
    }

    fn room_for(&self, length: usize) -> Option<usize> {
        if self.count == 0 {
            return (length <= ROOM).then_some(0);
        }
        if self.count == MOST {
            return None;
        }
        let oldest = usize::from(self.packets[self.first].start);
        let last = self.packets[(self.first + self.count - 1) % MOST];
        let end = usize::from(last.start) + usize::from(last.length);
        if end > oldest {
            if end + length <= ROOM {
                return Some(end);
            }
            return (length < oldest).then_some(0);
        }
        (end + length < oldest).then_some(end)
    }

    pub fn front(&self) -> Option<&[u8]> {
        let packet = self.packets[self.first];
        let start = usize::from(packet.start);
        (self.count > 0).then(|| &self.bytes[start..start + usize::from(packet.length)])
    }

    /// Part of the first packet has been used.
    pub fn advance(&mut self, bytes: usize, samples: u32) {
        let packet = &mut self.packets[self.first];
        let bytes = (bytes as u16).min(packet.length);
        let samples = (samples as u16).min(packet.samples);
        packet.start += bytes;
        packet.length -= bytes;
        packet.samples -= samples;
        self.samples -= u32::from(samples);
        if packet.length == 0 || packet.samples == 0 {
            self.drop_front();
        }
    }

    pub fn drop_front(&mut self) {
        if self.count > 0 {
            self.samples -= u32::from(self.packets[self.first].samples);
            self.first = (self.first + 1) % MOST;
            self.count -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_wait_their_turn_and_keep_their_bytes() {
        let mut packets = Packets::new();
        let (mut sent, mut read) = (0u32, 0u32);
        let packet = |n: u32| vec![n as u8; 300 + (n as usize * 37) % 700];
        for round in 0..5_000u32 {
            while packets.push(&packet(sent), 640) {
                sent += 1;
            }
            assert!(sent - read >= 12, "the line holds more than 100 ms of any format");
            for _ in 0..1 + round % 9 {
                assert_eq!(packets.front(), Some(&packet(read)[..]));
                packets.advance(100, 128);
                assert_eq!(packets.front().map(<[u8]>::len), Some(packet(read).len() - 100));
                packets.drop_front();
                read += 1;
            }
            assert_eq!(packets.samples(), (sent - read) * 640);
        }
    }
}
