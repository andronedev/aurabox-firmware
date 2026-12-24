mod common;

use audio::aac::{Decoder, FRAME};
use audio::{Decoded, Error};
use common::{Random, samples, snr};

const MUSIC: &[u8] = include_bytes!("data/music.latm");
const SHAPING: &[u8] = include_bytes!("data/shaping.latm");
const PULSES: &[u8] = include_bytes!("data/pulses.latm");

/// The packets of a LOAS stream, as A2DP carries them.
fn packets(mut stream: &[u8]) -> Vec<&[u8]> {
    let mut packets = vec![];
    while let [_, high, low, rest @ ..] = stream {
        let (packet, next) = rest.split_at((*high as usize & 0x1F) << 8 | *low as usize);
        packets.push(packet);
        stream = next;
    }
    packets
}

fn decode_all(decoder: &mut Decoder, stream: &[u8]) -> Vec<i16> {
    let mut out = vec![];
    for packet in packets(stream) {
        let mut samples = [0; FRAME];
        let decoded = decoder.decode(packet, &mut samples).unwrap();
        assert_eq!((decoded.consumed, decoded.samples), (packet.len(), FRAME));
        out.extend(samples);
    }
    out
}

/// Bits, to write packets with.
fn bits(fields: &[(u32, u32)]) -> Vec<u8> {
    let bits: Vec<u8> =
        fields.iter().flat_map(|&(value, count)| (0..count).rev().map(move |i| (value >> i & 1) as u8)).collect();
    bits.chunks(8).map(|byte| byte.iter().enumerate().fold(0, |sum, (i, bit)| sum | bit << (7 - i))).collect()
}

/// A mono frame of silence: no band at all.
const SILENCE: [(u32, u32); 8] = [(0, 3), (0, 4), (100, 8), (0, 4), (0, 6), (0, 1), (0, 3), (7, 3)];

#[test]
fn streams_match_the_reference_decoders() {
    let streams: [(&str, &[u8], &[u8], f64); 3] = [
        ("music", MUSIC, include_bytes!("data/music.pcm"), 85.0),
        // Not as loud: the rounding to 16 bits, in both, counts more.
        ("shaping", SHAPING, include_bytes!("data/shaping.pcm"), 65.0),
        ("pulses", PULSES, include_bytes!("data/pulses.pcm"), 65.0),
    ];
    for (name, stream, pcm, least) in streams {
        let quality = snr(&samples(pcm), &decode_all(&mut Decoder::new(), stream));
        assert!(quality > least, "{name}: {quality}");
    }
}

#[test]
fn the_configuration_of_an_iphone_is_understood() {
    // The second version of the syntax, 44.1 kHz, stereo.
    let mut packet = vec![0x47, 0xFC, 0x00, 0x00, 0xB0, 0x90, 0x80, 0x03, 0x00];
    packet.push(4);
    packet.extend(bits(&SILENCE));
    let decoded = Decoder::new().decode(&packet, &mut [1; FRAME]);
    assert_eq!(decoded, Ok(Decoded { consumed: packet.len(), samples: FRAME, sample_rate: 44_100 }));
}

#[test]
fn what_surrounds_the_sound_is_skipped() {
    // Data aligned on the next byte, then fillings of 0, 14 and 20 bytes: the last two have an escape.
    let data = [(6, 3), (0, 4), (4, 3), (0, 4), (1, 1), (2, 8), (0, 1), (0x5555, 16)];
    let fillings = [(6, 3), (0, 4), (6, 3), (15, 4), (0, 8), (0, 24), (0, 24), (0, 24), (0, 24), (0, 16)];
    let long_filling = [(6, 3), (15, 4), (6, 8), (0, 32), (0, 32), (0, 32), (0, 32), (0, 32)];
    let frame: Vec<(u32, u32)> = [&data[..], &fillings, &long_filling, &SILENCE].concat();
    let length = frame.iter().map(|(_, count)| count).sum::<u32>().div_ceil(8);
    let mut packet = vec![0x47, 0xFC, 0x00, 0x00, 0xB0, 0x90, 0x80, 0x03, 0x00, length as u8];
    packet.extend(bits(&frame));
    assert_eq!(Decoder::new().decode(&packet, &mut [1; FRAME]).map(|decoded| decoded.consumed), Ok(packet.len()));
}

#[test]
fn a_packet_can_hold_several_frames() {
    let mut fields = vec![(0, 2), (1, 1), (1, 6), (0, 7), (2, 5), (3, 4), (1, 4), (0, 3), (0, 3), (255, 8), (0, 2)];
    for _ in 0..2 {
        fields.push((4, 8));
        fields.extend(SILENCE);
    }
    let packet = bits(&fields);
    let decoded = Decoder::new().decode(&packet, &mut [1; 2 * FRAME]).unwrap();
    assert_eq!((decoded.samples, decoded.sample_rate), (2 * FRAME, 48_000));
    assert_eq!(Decoder::new().decode(&packet, &mut [0; FRAME]), Err(Error::OutputTooSmall));
}

#[test]
fn other_streams_are_refused() {
    let config = |object, rate, channels| {
        bits(&[
            (0, 2),
            (1, 1),
            (0, 13),
            (object, 5),
            (rate, 4),
            (channels, 4),
            (0, 3),
            (0, 3),
            (255, 8),
            (0, 2),
            (0, 32),
        ])
    };
    let check = |packet: &[u8], error| assert_eq!(Decoder::new().decode(packet, &mut [0; FRAME]), Err(error));
    check(&[], Error::Truncated);
    check(&bits(&[(1, 1), (0, 31)]), Error::Unconfigured);
    check(&config(2, 4, 2)[..5], Error::Truncated);
    check(&config(1, 4, 2), Error::Unsupported);
    check(&config(2, 13, 2), Error::Unsupported);
    check(&config(2, 4, 6), Error::Unsupported);
    check(&config(2, 4, 2), Error::Invalid);
}

#[test]
fn a_damaged_stream_leaves_the_decoder_usable() {
    let mut random = Random(5);
    let streams = [MUSIC, SHAPING, PULSES];
    let expected = streams.map(|stream| decode_all(&mut Decoder::new(), stream));
    let (mut decoder, mut out) = (Decoder::new(), [0; FRAME]);
    for round in 0..150 {
        for packet in streams.iter().flat_map(|stream| packets(stream)) {
            let mut packet = packet.to_vec();
            match round % 3 {
                0 => packet.truncate(random.below(packet.len())),
                1 => (0..1 + random.below(20)).for_each(|_| {
                    let bit = random.below(packet.len() * 8);
                    packet[bit / 8] ^= 1 << (bit % 8);
                }),
                _ => {
                    let from = random.below(packet.len());
                    packet.truncate(from);
                    packet.extend(random.bytes(800));
                }
            }
            _ = decoder.decode(&packet, &mut out);
        }
        if round % 10 == 0 {
            decoder.reset();
            let n = round / 10 % streams.len();
            assert_eq!(decode_all(&mut decoder, streams[n]), expected[n]);
        }
    }
}

#[test]
fn random_data_never_panics() {
    let mut random = Random(6);
    let (mut decoder, mut out) = (Decoder::new(), [0; FRAME]);
    for round in 0..5_000 {
        let length = random.below(900);
        let mut packet = random.bytes(length);
        if round % 4 > 0 {
            // A valid start, then a frame of any content.
            packet.splice(0..0, [0x47, 0xFC, 0x00, 0x00, 0xB0, 0x90, 0x80, 0x03, 0x00, (length % 255) as u8]);
        }
        _ = decoder.decode(&packet, &mut out);
    }
}
