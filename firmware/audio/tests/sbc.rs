mod common;
#[path = "common/sbc_reference.rs"]
mod reference;

use audio::sbc::{Decoder, MAX_SAMPLES};
use audio::{Decoded, Error};
use common::{Random, mono, snr};
use reference::Reference;

const RATES: [u32; 4] = [16_000, 32_000, 44_100, 48_000];

fn decode_all(stream: &[u8]) -> Vec<i16> {
    let (mut decoder, mut out, mut rest) = (Decoder::new(), vec![], stream);
    while !rest.is_empty() {
        let mut samples = [0; MAX_SAMPLES];
        let decoded = decoder.decode(rest, &mut samples).unwrap();
        out.extend(&samples[..decoded.samples]);
        rest = &rest[decoded.consumed..];
    }
    out
}

fn put_checksum(frame: &mut [u8]) {
    let (joint, stereo, bands) = (frame[1] & 0xC == 0xC, frame[1] & 0xC != 0, if frame[1] & 1 == 1 { 8 } else { 4 });
    let covered = if joint { bands } else { 0 } + 4 * bands * if stereo { 2 } else { 1 };
    let bit = |i: usize| frame[i / 8] >> (7 - i % 8) & 1;
    let bits = (8..24).chain(32..32 + covered).map(bit);
    frame[3] = bits.fold(0x0F, |crc, bit| if crc >> 7 != bit { crc << 1 ^ 0x1D } else { crc << 1 });
}

/// Any content is valid once the checksum is right. `loudest` is the largest scale factor.
fn random_frame(random: &mut Random, format: u8, bitpool: u8, loudest: u8) -> Vec<u8> {
    let mut frame = random.bytes(600);
    frame[..3].copy_from_slice(&[0x9C, format, bitpool]);
    let (channels, bands) = (if format & 0xC == 0 { 1 } else { 2 }, if format & 1 == 1 { 8 } else { 4 });
    let first = if format & 0xC == 0xC { bands } else { 0 };
    for scale in 0..channels * bands {
        let (byte, high) = (4 + (first + 4 * scale) / 8, (first + 4 * scale) % 8 == 0);
        let value = random.below(loudest as usize + 1) as u8;
        frame[byte] = if high { frame[byte] & 0x0F | value << 4 } else { frame[byte] & 0xF0 | value };
    }
    put_checksum(&mut frame);
    frame
}

#[test]
fn streams_match_ffmpeg() {
    let stereo = decode_all(include_bytes!("data/stereo.sbc"));
    let quality = snr(&mono(include_bytes!("data/stereo.pcm"), 2), &stereo);
    assert!(quality > 75.0, "{quality}");
    let joint = decode_all(include_bytes!("data/joint.sbc"));
    let quality = snr(&mono(include_bytes!("data/joint.pcm"), 2), &joint);
    assert!(quality > 75.0, "{quality}");
}

#[test]
fn every_mode_matches_the_specification() {
    let mut random = Random(1);
    for format in 0..=255u8 {
        let (bands, mode) = (if format & 1 == 1 { 8 } else { 4 }, format >> 2 & 3);
        let most = 16 * bands * if mode < 2 { 1 } else { 2 };
        for bitpool in [2, 19, 53, most.min(250)] {
            let (mut decoder, mut reference) = (Decoder::new(), Reference::new());
            let (mut expected, mut decoded): (Vec<f64>, Vec<i16>) = (vec![], vec![]);
            for _ in 0..4 {
                let frame = random_frame(&mut random, format, bitpool as u8, 10);
                let mut out = [0; MAX_SAMPLES];
                let result = decoder.decode(&frame, &mut out).unwrap();
                assert_eq!(result.sample_rate, RATES[format as usize >> 6]);
                assert_eq!(result.samples, bands * 4 * (format as usize >> 4 & 3) + 4 * bands);
                expected.extend(reference.decode(&frame[..result.consumed]));
                decoded.extend(&out[..result.samples]);
            }
            // The rounding to 16 bits limits the quietest ones.
            let worst = expected.iter().zip(&decoded).map(|(x, y)| (x - *y as f64).abs()).fold(0.0, f64::max);
            assert!(worst < 1.5, "format {format:#x}, bitpool {bitpool}: {worst}");
        }
    }
}

#[test]
fn loud_mixes_saturate() {
    let mut random = Random(2);
    let (mut decoder, mut reference, mut clipped) = (Decoder::new(), Reference::new(), 0);
    for _ in 0..50 {
        let frame = random_frame(&mut random, 0xBD, 53, 15);
        let mut out = [0; MAX_SAMPLES];
        decoder.decode(&frame, &mut out).unwrap();
        for (expected, decoded) in reference.decode(&frame).into_iter().zip(out) {
            clipped += (expected.abs() > 32_768.0) as usize;
            assert!((expected.clamp(-32_768.0, 32_767.0) - decoded as f64).abs() < 32.0);
        }
    }
    assert!(clipped > 1_000);
}

#[test]
fn a_change_of_format_forgets_the_past() {
    let mut random = Random(3);
    let (eight, four) = (random_frame(&mut random, 0xBD, 53, 10), random_frame(&mut random, 0xBC, 53, 10));
    let decode = |frames: &[&[u8]]| {
        let (mut decoder, mut out) = (Decoder::new(), [0; MAX_SAMPLES]);
        frames.iter().for_each(|frame| _ = decoder.decode(frame, &mut out).unwrap());
        out[..64].to_vec()
    };
    assert_eq!(decode(&[&eight, &four]), decode(&[&four]));
}

#[test]
fn damage_is_reported_and_harmless() {
    let stream = include_bytes!("data/stereo.sbc");
    let (mut decoder, mut out) = (Decoder::new(), [0; MAX_SAMPLES]);
    let Decoded { consumed, .. } = decoder.decode(stream, &mut out).unwrap();
    let mut check = |frame: &[u8], out: &mut [i16], error| assert_eq!(decoder.decode(frame, out), Err(error));
    let frame = &stream[consumed..2 * consumed];
    check(&[], &mut out, Error::Truncated);
    check(&frame[..consumed - 1], &mut out, Error::Truncated);
    check(&frame[1..], &mut out, Error::Invalid);
    check(frame, &mut [0; 127], Error::OutputTooSmall);
    for bit in (8..16).chain(24..32 + 64) {
        let mut frame = stream[consumed..].to_vec();
        frame[bit / 8] ^= 0x80 >> (bit % 8);
        assert!(decoder.decode(&frame, &mut out).is_err(), "bit {bit}");
    }

    let mut clean = Decoder::new();
    let mut expected = [0; MAX_SAMPLES];
    clean.decode(stream, &mut expected).unwrap();
    clean.decode(frame, &mut expected).unwrap();
    decoder.decode(frame, &mut out).unwrap();
    assert_eq!(out, expected);
}

#[test]
fn random_data_never_panics() {
    let mut random = Random(4);
    let (mut decoder, mut out) = (Decoder::new(), [0; MAX_SAMPLES]);
    for round in 0..20_000 {
        let length = random.below(700);
        let mut frame = random.bytes(length);
        // Most rounds get past the header, and half of them past the checksum.
        if frame.len() > 100 && round % 8 > 0 {
            frame[0] = 0x9C;
            if round % 2 == 0 {
                put_checksum(&mut frame);
            }
        }
        _ = decoder.decode(&frame, &mut out);
    }
}
