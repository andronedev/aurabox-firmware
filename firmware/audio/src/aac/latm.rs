//! The configuration that travels with AAC over A2DP: `StreamMuxConfig` of ISO/IEC 14496-3, 1.7.3.

use crate::Error;
use crate::bits::BitReader;

pub const SAMPLE_RATES: [u32; 13] =
    [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350];

const AAC_LC: u32 = 2;
/// Wrappers that name the rate of an extension, SBR or PS, which plays without it at half the band.
const EXTENSIONS: [u32; 2] = [5, 29];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Index in `SAMPLE_RATES`.
    pub rate: usize,
    /// AAC frames in each packet.
    pub frames: usize,
}

impl Config {
    pub fn read(reader: &mut BitReader) -> Result<Self, Error> {
        let version = reader.read(1);
        if version == 1 && reader.read_flag() {
            return Err(Error::Unsupported);
        }
        if version == 1 {
            read_value(reader); // The state of the encoder's bit reservoir.
        }
        let same_framing = reader.read_flag();
        let frames = reader.read(6) as usize + 1;
        let (programs, layers) = (reader.read(4), reader.read(3));
        if !same_framing || programs != 0 || layers != 0 {
            return Err(Error::Unsupported);
        }

        let rate = if version == 1 {
            let length = read_value(reader) as usize;
            let end = reader.position().saturating_add(length);
            let rate = read_audio_config(reader)?;
            if reader.position() > end || reader.is_past_end() {
                return Err(Error::Invalid);
            }
            while reader.position() < end && !reader.is_past_end() {
                reader.read((end - reader.position()).min(BitReader::MAX as usize) as u32);
            }
            rate
        } else {
            read_audio_config(reader)?
        };

        if reader.read(3) != 0 {
            return Err(Error::Unsupported); // Frames of a fixed length, made for other codecs.
        }
        reader.read(8); // The state of the reservoir, again.
        if reader.read_flag() {
            // The length of other data, which comes after the frames and is left there.
            if version == 1 {
                read_value(reader);
            } else {
                while reader.read_flag() && !reader.is_past_end() {
                    reader.read(8);
                }
                reader.read(8);
            }
        }
        if reader.read_flag() {
            reader.read(8); // A checksum. The radio link has its own.
        }
        if reader.is_past_end() { Err(Error::Truncated) } else { Ok(Self { rate, frames }) }
    }
}

/// `LatmGetValue`.
fn read_value(reader: &mut BitReader) -> u32 {
    let bytes = reader.read(2) + 1;
    (0..bytes).fold(0, |value, _| value << 8 | reader.read(8))
}

/// `AudioSpecificConfig`. The number of channels is not kept: each frame tells it.
fn read_audio_config(reader: &mut BitReader) -> Result<usize, Error> {
    let mut object = read_object(reader);
    let rate = read_rate(reader)?;
    let channels = reader.read(4);
    if EXTENSIONS.contains(&object) {
        read_rate(reader)?;
        object = read_object(reader);
    }
    let (short_frames, core_coder, _extension) = (reader.read_flag(), reader.read_flag(), reader.read_flag());
    if object != AAC_LC || !(1..=2).contains(&channels) || short_frames || core_coder {
        return Err(Error::Unsupported);
    }
    Ok(rate)
}

fn read_object(reader: &mut BitReader) -> u32 {
    match reader.read(5) {
        31 => 32 + reader.read(6),
        object => object,
    }
}

fn read_rate(reader: &mut BitReader) -> Result<usize, Error> {
    let index = match reader.read(4) as usize {
        15 => {
            let rate = reader.read(24);
            SAMPLE_RATES.iter().position(|known| *known == rate)
        }
        index => Some(index),
    };
    index.filter(|index| *index < SAMPLE_RATES.len()).ok_or(Error::Unsupported)
}
