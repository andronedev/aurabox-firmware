//! The waiting line of packets, still encoded: ten times smaller than sound. A lost
//! packet keeps its place in it, empty.

/// Phone calls need some of that memory.
const ROOM: usize = if cfg!(feature = "calls") { 10 } else { 11 } * 1024;
const MOST: usize = 64;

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

    /// Two thirds of the bytes are taken: the rest is for what comes in bursts, and for the end of
    /// the buffer, where a packet may not fit.
    pub fn is_filling_up(&self) -> bool {
        let packets = (0..self.count).map(|i| self.packets[(self.first + i) % MOST]);
        packets.map(|packet| usize::from(packet.length)).sum::<usize>() > ROOM * 2 / 3
    }

    pub fn push(&mut self, bytes: &[u8], samples: u32) -> bool {
        let (Ok(length), Ok(samples_kept)) = (u16::try_from(bytes.len()), u16::try_from(samples)) else {
            return false;
        };
        // Even empty, a packet has a byte of its own: no two start at the same place.
        let Some(start) = self.room_for(bytes.len().max(1)) else { return false };
        self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
        self.packets[(self.first + self.count) % MOST] =
            Packet { start: start as u16, length, samples: samples_kept };
        self.count += 1;
        self.samples += samples;
        true
    }

    /// Adds bytes to the last packet.
    pub fn extend(&mut self, bytes: &[u8]) -> bool {
        if self.count == 0 {
            return false;
        }
        let last = (self.first + self.count - 1) % MOST;
        let (start, length) = (usize::from(self.packets[last].start), usize::from(self.packets[last].length));
        let whole = length + bytes.len();
        // As if the last packet was not there yet, to find where the whole of it fits.
        self.count -= 1;
        let room = self.room_for(whole);
        self.count += 1;
        let Some(place) = room else { return false };
        self.bytes.copy_within(start..start + length, place);
        self.bytes[place + length..place + whole].copy_from_slice(bytes);
        self.packets[last].start = place as u16;
        self.packets[last].length = whole as u16;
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
        let end = usize::from(last.start) + usize::from(last.length).max(1);
        if end > oldest {
            if end + length <= ROOM {
                return Some(end);
            }
            return (length < oldest).then_some(0);
        }
        (end + length < oldest).then_some(end)
    }

    /// The bytes of the first packet and the samples it stands for.
    pub fn front(&self) -> Option<(&[u8], usize)> {
        let packet = self.packets[self.first];
        let start = usize::from(packet.start);
        (self.count > 0).then(|| (&self.bytes[start..start + usize::from(packet.length)], packet.samples.into()))
    }

    /// The first packet makes no sense: only its place is kept.
    pub fn empty_front(&mut self) {
        self.packets[self.first].length = 0;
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
        if packet.samples == 0 || bytes > 0 && packet.length == 0 {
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
                assert_eq!(packets.front(), Some((&packet(read)[..], 640)));
                packets.advance(100, 128);
                assert_eq!(packets.front().map(|(bytes, _)| bytes.len()), Some(packet(read).len() - 100));
                packets.drop_front();
                read += 1;
            }
            assert_eq!(packets.samples(), (sent - read) * 640);
        }
    }
    #[test]
    fn packets_cut_in_pieces_are_put_together() {
        let mut packets = Packets::new();
        let piece = |n: u32| vec![n as u8; ROOM / 18];
        assert!(!packets.extend(&piece(0)), "nothing to add to");
        for n in 0..200 {
            assert!(packets.push(&piece(n), 1024) && packets.extend(&piece(n + 1)), "{n}");
            if n >= 6 {
                let (bytes, samples) = packets.front().unwrap();
                assert_eq!((bytes, samples), (&[piece(n - 6), piece(n - 5)].concat()[..], 1024));
                packets.drop_front();
            }
        }
    }

    #[test]
    fn a_lost_packet_keeps_its_place() {
        let mut packets = Packets::new();
        assert!(packets.push(&[], 1_920) && packets.push(&[7; 10], 128));
        assert_eq!((packets.front(), packets.samples()), (Some((&[][..], 1_920)), 2_048));
        packets.advance(0, 1_024);
        assert_eq!(packets.front(), Some((&[][..], 896)));
        packets.advance(0, 896);
        assert_eq!(packets.front(), Some((&[7; 10][..], 128)));
        packets.empty_front();
        assert_eq!(packets.front(), Some((&[][..], 128)));
    }
}
