//! A phone whose clock is slightly wrong plays for a while.

use bluetooth::avdtp::{Codec, Format, Media};
use player::Player;

const FORMAT: Format = Format { codec: Codec::Sbc, sample_rate: 44_100, channels: 2 };
const OUTPUT_RATE: u32 = 44_118;

/// One frame of silence with a valid header: 44.1 kHz, mono, 16 blocks, 8 bands, bitpool 2.
fn frame() -> Vec<u8> {
    let mut frame = vec![0x9C, 0xB1, 2, 0, 0, 0, 0, 0];
    frame.resize(8 + 4, 0);
    frame[3] = crc(&[0xB1, 2, 0, 0, 0, 0]);
    frame
}

fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0x0F, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| if crc & 0x80 != 0 { crc << 1 ^ 0x1D } else { crc << 1 })
    })
}

struct Phone {
    payload: Vec<u8>,
    sequence: u16,
}

impl Phone {
    fn new() -> Self {
        let mut payload = vec![5];
        payload.extend(frame().repeat(5));
        Self { payload, sequence: 0 }
    }

    fn send(&mut self, player: &mut Player) {
        player.receive(&Media { sequence: self.sequence, timestamp: 0, payload: &self.payload });
        self.sequence = self.sequence.wrapping_add(1);
    }
}

/// Runs `seconds` with a phone running `drift` faster than it should, sending packets
/// in bursts of `burst`.
fn play(seconds: u32, drift: f64, burst: u32) -> (Player, Vec<u32>) {
    let mut player = Player::new();
    let mut phone = Phone::new();
    player.set_volume(64);
    player.start(FORMAT, OUTPUT_RATE);
    let mut silences = Vec::new();
    let mut out = [0; 64];
    let (mut sent, mut played) = (0.0, 0.0);
    while played < f64::from(seconds) {
        while sent <= played {
            for _ in 0..burst {
                phone.send(&mut player);
            }
            sent += f64::from(burst) * 640.0 / 44_100.0 / drift;
        }
        if !player.pull(&mut out) {
            silences.push((played * 1_000.0) as u32);
        }
        played += out.len() as f64 / f64::from(OUTPUT_RATE);
    }
    (player, silences)
}

#[test]
fn the_line_never_runs_dry_whatever_the_clocks() {
    std::thread::scope(|scope| {
        for (drift, burst) in [(1.0, 1), (1.0005, 1), (0.9995, 1), (1.0, 4), (1.0002, 5), (0.9998, 5)] {
            scope.spawn(move || {
                let (player, silences) = play(600, drift, burst);
                let counters = player.counters();
                assert_eq!((counters.gaps, counters.damaged, counters.missing), (0, 0, 0), "{drift} {burst}");
                assert!(silences.last() < Some(&200), "the music starts within 0.2 s, then never stops");
            });
        }
    });
}

#[test]
fn lost_and_damaged_packets_are_counted_and_survived() {
    let mut player = Player::new();
    let mut phone = Phone::new();
    player.start(FORMAT, OUTPUT_RATE);
    for n in 0..12 {
        if n % 4 == 3 {
            phone.sequence += 2;
        }
        phone.send(&mut player);
    }
    player.receive(&Media { sequence: phone.sequence, timestamp: 0, payload: &[] });
    player.receive(&Media { sequence: phone.sequence, timestamp: 0, payload: &[2, 0x9C, 0xB1, 9, 9, 9] });
    let counters = player.counters();
    assert_eq!((counters.missing, counters.damaged), (6, 1));
    let mut out = [0; 256];
    while player.pull(&mut out) {}
    assert_eq!(player.counters().gaps, 1);
    assert!(player.counters().damaged > 1);
}

#[test]
fn a_phone_that_floods_does_not_break_the_line() {
    let mut player = Player::new();
    let mut phone = Phone::new();
    player.start(FORMAT, OUTPUT_RATE);
    for _ in 0..1_000 {
        phone.send(&mut player);
    }
    assert!(player.pull(&mut [0; 256]));
    player.stop();
    assert!(!player.pull(&mut [0; 256]));
}
