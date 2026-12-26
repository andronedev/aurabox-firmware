//! A phone whose clock is slightly wrong plays for a while.

use bluetooth::avdtp::{Codec, Format, Media};
use player::{Counters, Player};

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
        player.receive(&Media { sequence: self.sequence, timestamp: 0, is_last: true, payload: &self.payload });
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
    player.receive(&Media { sequence: phone.sequence, timestamp: 0, is_last: true, payload: &[] });
    player.receive(&Media { sequence: phone.sequence, timestamp: 0, is_last: true, payload: &[2, 0x9C, 0xB1, 9, 9, 9] });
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

/// The packets of a LOAS stream, as A2DP carries them.
fn aac_packets() -> Vec<&'static [u8]> {
    let mut stream = &include_bytes!("../../audio/tests/data/music.latm")[..];
    let mut packets = Vec::new();
    while let [_, high, low, rest @ ..] = stream {
        let (packet, next) = rest.split_at((usize::from(*high) & 0x1F) << 8 | usize::from(*low));
        packets.push(packet);
        stream = next;
    }
    packets
}

const AAC: Format = Format { codec: Codec::Aac, sample_rate: 44_100, channels: 2 };

/// Plays 60 frames; a frame may be cut in pieces, and pieces may be lost.
fn play_aac(piece: usize, is_lost: impl Fn(u16) -> bool) -> (Player, Vec<i16>) {
    let mut player = Player::new();
    player.set_volume(100);
    player.start(AAC, OUTPUT_RATE);
    let (mut heard, mut sequence) = (Vec::new(), 0);
    // The first frame carries the configuration.
    for (time, packet) in aac_packets().iter().cycle().take(60).enumerate() {
        let mut pieces = packet.chunks(piece).peekable();
        while let Some(payload) = pieces.next() {
            let media = Media { sequence, timestamp: time as u32, is_last: pieces.peek().is_none(), payload };
            if !is_lost(sequence) {
                player.receive(&media);
            }
            sequence += 1;
        }
        let mut out = [0; 1_024];
        player.pull(&mut out);
        heard.extend(out);
    }
    (player, heard)
}

#[test]
fn aac_plays_whole_or_in_pieces() {
    let (player, whole) = play_aac(usize::MAX, |_| false);
    assert_eq!(player.counters(), Counters { packets: 60, ..Counters::default() });
    assert!(whole.iter().any(|&sample| sample > 1_000));
    let (player, cut) = play_aac(300, |_| false);
    assert_eq!((player.counters().damaged, player.counters().missing), (0, 0));
    assert!(cut == whole);
}

#[test]
fn a_lost_packet_is_hidden() {
    let (_, whole) = play_aac(usize::MAX, |_| false);
    let (player, holed) = play_aac(usize::MAX, |sequence| sequence == 30);
    let counters = player.counters();
    assert_eq!((counters.missing, counters.damaged, counters.gaps), (1, 0, 0));
    let step = |sound: &[i16]| sound.windows(2).map(|pair| u32::from(pair[0].abs_diff(pair[1]))).max().unwrap();
    assert!(step(&holed) <= step(&whole) * 5 / 4, "no click: {} {}", step(&holed), step(&whole));
    // Time went on: a while later the music is the same again.
    let end = whole.len() - 8 * 1_024;
    let apart = whole[end..].iter().zip(&holed[end..]).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(apart < 300, "{apart}");
}

/// The finest setting offered, 603 kbit/s, fills the memory before the line has its usual length.
#[test]
fn the_heaviest_sound_starts_and_goes_on() {
    let mut frame = vec![0x9C, 0xFD, 94, crc(&[&[0xFD, 94][..], &[0; 9]].concat())];
    frame.resize(4 + 9 + 2 * 94, 0);
    let mut phone = Phone { payload: [vec![5], frame.repeat(5)].concat(), sequence: 0 };
    let mut player = Player::new();
    player.start(Format { sample_rate: 48_000, ..FORMAT }, 48_077);
    let (mut sent, mut silences) = (0, 0);
    // Forty seconds, two packets at a time.
    for block in 0..30_000u64 {
        while sent <= block * 64 * 48_000 / 48_077 {
            phone.send(&mut player);
            phone.send(&mut player);
            sent += 1_280;
        }
        silences += u32::from(!player.pull(&mut [0; 64]));
    }
    assert!(silences < 150, "{silences} blocks of silence");
    assert_eq!(player.counters(), Counters { packets: player.counters().packets, missing: 0, damaged: 0, gaps: 0 });
}
