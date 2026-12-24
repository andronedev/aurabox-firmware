//! AAC-LC as it travels over A2DP: LATM packets with their configuration in band (RFC 3016).
//!
//! The channels of a pair are mixed before the filterbank whenever their windows are the same,
//! which is nearly always. Extensions of the band, SBR and PS, are left out.

mod bands;
mod channel;
mod codebooks;
mod filterbank;
mod latm;
mod spectrum;
mod tns;

use crate::bits::BitReader;
use crate::{Decoded, Error};
use bands::{BANDS, MAX_BANDS};
use channel::{Channel, Layout};
use filterbank::{Filterbank, Shape};
use latm::{Config, SAMPLE_RATES};
use spectrum::{Relation, render_pair, render_single};

/// Samples of each frame. A packet holds one, but the format allows more.
pub const FRAME: usize = 1024;

/// About 12 KB, to place in a static: all zeros at first, it takes no room in the program.
pub struct Decoder {
    config: Option<Config>,
    /// Only used during a frame: too large for the stack.
    spectra: [[i32; FRAME]; 2],
    filterbank: Filterbank,
    /// The windows that ended the last frame, for each channel.
    shapes: [Shape; 2],
    /// Of the noise that replaces some bands.
    seed: u32,
}

impl Decoder {
    pub const fn new() -> Self {
        Self {
            config: None,
            spectra: [[0; FRAME]; 2],
            filterbank: Filterbank::new(),
            shapes: [Shape::Sine; 2],
            seed: 0,
        }
    }

    /// Forgets the past, before a stream that does not follow the last one.
    pub fn reset(&mut self) {
        self.config = None;
        self.shapes = [Shape::Sine; 2];
        self.filterbank.reset();
    }

    /// Decodes a packet: one `AudioMuxElement`, without the header of RTP. A packet split by the
    /// radio link has to be put together first. Takes about 2.5 KB of stack: not inlined, so that
    /// the caller does not take them too.
    #[inline(never)]
    pub fn decode(&mut self, packet: &[u8], out: &mut [i16]) -> Result<Decoded, Error> {
        let mut reader = BitReader::new(packet);
        let same_config = reader.read_flag();
        if packet.is_empty() {
            return Err(Error::Truncated);
        }
        if !same_config {
            let config = Config::read(&mut reader)?;
            if self.config != Some(config) {
                self.reset();
                self.config = Some(config);
            }
        }
        let config = self.config.ok_or(Error::Unconfigured)?;
        let samples = config.frames * FRAME;
        let out = out.get_mut(..samples).ok_or(Error::OutputTooSmall)?;
        for out in out.as_chunks_mut().0 {
            let mut length = 0;
            loop {
                let more = reader.read(8) as usize;
                length += more;
                if more != 255 {
                    break;
                }
            }
            let end = reader.position() + 8 * length;
            if end > 8 * packet.len() {
                return Err(Error::Truncated);
            }
            self.decode_frame(&mut reader, end, config.rate, out)?;
            reader.seek(end);
        }
        let consumed = reader.position().div_ceil(8);
        Ok(Decoded { consumed, samples, sample_rate: SAMPLE_RATES[config.rate] })
    }

    /// `raw_data_block`, up to a position in bits.
    fn decode_frame(
        &mut self,
        reader: &mut BitReader,
        end: usize,
        rate: usize,
        out: &mut [i16; FRAME],
    ) -> Result<(), Error> {
        let start = reader.position();
        let mut channels = [Channel::EMPTY; 2];
        let mut relation = Relation { middle_side: [false; MAX_BANDS], one_by_one: false };
        let mut count = 0;
        loop {
            if reader.position() >= end {
                return Err(Error::Invalid);
            }
            match reader.read(3) {
                element @ (SINGLE | PAIR) if count == 0 => {
                    reader.read(4);
                    self.spectra.as_flattened_mut().fill(0);
                    count = 1 + element as usize;
                    if element == PAIR {
                        self.read_pair(reader, rate, &mut channels, &mut relation)?;
                    } else {
                        channels[0].read(reader, &BANDS[rate], None, &mut self.spectra[0])?;
                    }
                }
                DATA => {
                    reader.read(4);
                    let align = reader.read_flag();
                    let mut length = reader.read(8) as usize;
                    if length == 255 {
                        length += reader.read(8) as usize;
                    }
                    let padding = if align { (start + 8 * end - reader.position()) % 8 } else { 0 };
                    reader.seek(reader.position() + padding + 8 * length);
                }
                FILL => {
                    let mut length = reader.read(4) as usize;
                    if length == 15 {
                        length = 14 + reader.read(8) as usize;
                    }
                    reader.seek(reader.position() + 8 * length);
                }
                END => break,
                _ => return Err(Error::Unsupported),
            }
        }
        if count == 0 || reader.position() > end {
            return Err(Error::Invalid);
        }
        self.synthesize(&channels[..count], &relation, out);
        Ok(())
    }

    /// `channel_pair_element`.
    fn read_pair(
        &mut self,
        reader: &mut BitReader,
        rate: usize,
        channels: &mut [Channel; 2],
        relation: &mut Relation,
    ) -> Result<(), Error> {
        let mut shared = None;
        if reader.read_flag() {
            let layout = Layout::read(reader, &BANDS[rate])?;
            shared = Some(layout);
            let bands = &mut relation.middle_side[..layout.groups() * layout.bands];
            match reader.read(2) {
                0 => {}
                1 => {
                    relation.one_by_one = true;
                    bands.iter_mut().for_each(|band| *band = reader.read_flag());
                }
                2 => bands.fill(true),
                _ => return Err(Error::Invalid),
            }
        }
        for (channel, spectrum) in channels.iter_mut().zip(&mut self.spectra) {
            channel.read(reader, &BANDS[rate], shared, spectrum)?;
        }
        Ok(())
    }

    /// Nothing can fail from here: a damaged frame has left the filterbank as it was.
    fn synthesize(&mut self, channels: &[Channel], relation: &Relation, out: &mut [i16; FRAME]) {
        let spectra = &mut self.spectra;
        let window = |i: usize| {
            let layout = &channels[i].layout;
            (layout.sequence, self.shapes[i], layout.shape)
        };
        let mut separate = channels.len();
        if let [left, right] = channels {
            let same_windows = window(0) == window(1);
            let mix = same_windows && left.filter_count + right.filter_count == 0;
            render_pair([left, right], relation, mix, spectra, &mut self.seed);
            if same_windows {
                separate = 1;
            }
            if !mix {
                shape_noise(channels, spectra);
                if same_windows {
                    let [left, right] = spectra;
                    left.iter_mut().zip(right).for_each(|(left, right)| *left += *right);
                }
            }
        } else {
            render_single(&channels[0], 0, &mut spectra[0], &mut self.seed);
            shape_noise(channels, spectra);
        }
        for (i, spectrum) in spectra[..separate].iter_mut().enumerate() {
            let (sequence, last, shape) = window(i);
            self.filterbank.add(spectrum, sequence, last, shape);
        }
        self.filterbank.finish(&spectra[..separate], out);
        self.shapes = [channels[0].layout.shape, channels[channels.len() - 1].layout.shape];
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

fn shape_noise(channels: &[Channel], spectra: &mut [[i32; FRAME]; 2]) {
    for (channel, spectrum) in channels.iter().zip(spectra) {
        for filter in &channel.filters[..channel.filter_count] {
            filter.apply(spectrum);
        }
    }
}

/// `id_syn_ele`.
const SINGLE: u32 = 0;
const PAIR: u32 = 1;
const DATA: u32 = 4;
const FILL: u32 = 6;
const END: u32 = 7;
