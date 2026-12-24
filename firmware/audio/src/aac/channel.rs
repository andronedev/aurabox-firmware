//! What a frame says of one channel: `individual_channel_stream` of the standard.

use super::FRAME;
use super::bands::{Bands, MAX_BANDS};
use super::codebooks::{Codebook, SCALE_FACTORS, SPECTRAL};
use super::filterbank::{Sequence, Shape};
use super::tns::{Filter, MAX_ORDER};
use crate::Error;
use crate::bits::BitReader;

/// Codebooks from this one on are not codebooks: the band has no lines in the stream.
pub const NOISE: u8 = 13;
/// The right channel is the left one, inverted with the first of these.
pub const INTENSITY_INVERTED: u8 = 14;
pub const INTENSITY: u8 = 15;

const ESCAPE: u8 = 11;
const LARGEST: i32 = 8191;

/// How the frame is cut in time and in bands: `ics_info`.
#[derive(Clone, Copy)]
pub struct Layout {
    pub sequence: Sequence,
    pub shape: Shape,
    /// Bands used in each window.
    pub bands: usize,
    /// The group of each window. A group shares its codebooks and scale factors.
    group: [u8; 8],
    /// The start of each band, up to the end of the last possible one.
    pub starts: &'static [u16],
    /// Bands where noise shaping stops.
    shaped: usize,
}

impl Layout {
    pub const EMPTY: Self =
        Self { sequence: Sequence::Long, shape: Shape::Sine, bands: 0, group: [0; 8], starts: &[0], shaped: 0 };

    pub fn read(reader: &mut BitReader, bands: &'static Bands) -> Result<Self, Error> {
        reader.read(1);
        let sequence = [Sequence::Long, Sequence::Start, Sequence::Short, Sequence::Stop][reader.read(2) as usize];
        let shape = if reader.read_flag() { Shape::KaiserBessel } else { Shape::Sine };
        let mut layout = Self { sequence, shape, starts: bands.long, shaped: bands.long_shaped.into(), ..Self::EMPTY };
        if sequence == Sequence::Short {
            (layout.starts, layout.shaped) = (bands.short, bands.short_shaped.into());
            layout.bands = reader.read(4) as usize;
            for window in 1..8 {
                let same = reader.read_flag();
                layout.group[window] = layout.group[window - 1] + !same as u8;
            }
        } else {
            layout.bands = reader.read(6) as usize;
            if reader.read_flag() {
                return Err(Error::Unsupported); // Prediction, which AAC-LC does not have.
            }
        }
        if layout.bands >= layout.starts.len() { Err(Error::Invalid) } else { Ok(layout) }
    }

    pub fn windows(&self) -> usize {
        if self.sequence == Sequence::Short { 8 } else { 1 }
    }

    pub fn groups(&self) -> usize {
        self.group[7] as usize + 1
    }

    /// Where the side information of a band is.
    pub fn index(&self, window: usize, band: usize) -> usize {
        self.group[window & 7] as usize * self.bands + band
    }

    /// The lines of a band, in a frame where the windows follow each other.
    pub fn lines(&self, window: usize, band: usize) -> core::ops::Range<usize> {
        let first = window * (FRAME / 8);
        first + self.starts[band] as usize..first + self.starts[band + 1] as usize
    }
}

pub struct Channel {
    pub layout: Layout,
    /// For each band of each group, its codebook. 0 is silence.
    pub books: [u8; MAX_BANDS],
    /// In quarters of a power of two: the gain of the band, the energy of its noise, or how much
    /// lower than the left channel it is.
    pub gains: [i16; MAX_BANDS],
    pub filters: [Filter; 8],
    pub filter_count: usize,
}

impl Channel {
    pub const EMPTY: Self = Self {
        layout: Layout::EMPTY,
        books: [0; MAX_BANDS],
        gains: [0; MAX_BANDS],
        filters: [Filter::EMPTY; 8],
        filter_count: 0,
    };

    /// Reads all of the channel; `spectrum` has to be zero, and receives the quantized lines.
    /// `layout` is given when the two channels share it.
    pub fn read(
        &mut self,
        reader: &mut BitReader,
        bands: &'static Bands,
        layout: Option<Layout>,
        spectrum: &mut [i32; FRAME],
    ) -> Result<(), Error> {
        let global_gain = reader.read(8) as i16;
        self.layout = match layout {
            Some(layout) => layout,
            None => Layout::read(reader, bands)?,
        };
        self.read_books(reader)?;
        self.read_gains(reader, global_gain)?;
        let pulses = if reader.read_flag() { Some(self.read_pulses(reader)?) } else { None };
        self.filter_count = 0;
        if reader.read_flag() {
            self.read_filters(reader)?;
        }
        if reader.read_flag() {
            return Err(Error::Unsupported); // Gain control, which AAC-LC does not have.
        }
        self.read_spectrum(reader, spectrum);
        if let Some(pulses) = pulses {
            self.add_pulses(&pulses, spectrum);
        }
        if reader.is_past_end() { Err(Error::Truncated) } else { Ok(()) }
    }

    fn read_books(&mut self, reader: &mut BitReader) -> Result<(), Error> {
        let bits = if self.layout.sequence == Sequence::Short { 3 } else { 5 };
        for group in 0..self.layout.groups() {
            let mut left = &mut self.books[group * self.layout.bands..][..self.layout.bands];
            while !left.is_empty() {
                let book = reader.read(4) as u8;
                let mut length = 0;
                loop {
                    let more = reader.read(bits);
                    length += more as usize;
                    if more != (1 << bits) - 1 {
                        break;
                    }
                }
                if book == 12 || length > left.len() || reader.is_past_end() {
                    return Err(Error::Invalid);
                }
                let (section, rest) = left.split_at_mut(length);
                section.fill(book);
                left = rest;
            }
        }
        Ok(())
    }

    fn read_gains(&mut self, reader: &mut BitReader, global_gain: i16) -> Result<(), Error> {
        let mut gain = global_gain;
        let mut noise = global_gain - 90;
        let mut position = 0;
        let mut first_noise = true;
        let bands = self.layout.groups() * self.layout.bands;
        for (book, out) in self.books.iter().zip(&mut self.gains).take(bands) {
            let mut change = || SCALE_FACTORS.read(reader) as i16 - 60;
            *out = match *book {
                0 => 0,
                NOISE => {
                    noise += if first_noise { reader.read(9) as i16 - 256 } else { change() };
                    first_noise = false;
                    noise
                }
                INTENSITY_INVERTED | INTENSITY => {
                    position += change();
                    -position
                }
                _ => {
                    gain += change();
                    if !(0..256).contains(&gain) {
                        return Err(Error::Invalid);
                    }
                    gain - 100
                }
            };
        }
        Ok(())
    }

    fn read_pulses(&self, reader: &mut BitReader) -> Result<Pulses, Error> {
        let count = reader.read(2) as usize + 1;
        let first = reader.read(6) as usize;
        if self.layout.sequence == Sequence::Short || first >= self.layout.starts.len() {
            return Err(Error::Invalid);
        }
        let mut line = self.layout.starts[first] as usize;
        let mut pulses = Pulses { count, pulses: [(0, 0); 4] };
        for pulse in &mut pulses.pulses[..count] {
            line += reader.read(5) as usize;
            *pulse = (line, reader.read(4) as i32);
        }
        if line >= FRAME { Err(Error::Invalid) } else { Ok(pulses) }
    }

    fn add_pulses(&self, pulses: &Pulses, spectrum: &mut [i32; FRAME]) {
        for &(line, height) in &pulses.pulses[..pulses.count] {
            let band = self.layout.starts.partition_point(|start| *start as usize <= line) - 1;
            if band < self.layout.bands && (1..=ESCAPE).contains(&self.books[band]) {
                let quantized = &mut spectrum[line];
                *quantized += if *quantized > 0 { height } else { -height };
                *quantized = (*quantized).clamp(-LARGEST, LARGEST);
            }
        }
    }

    fn read_filters(&mut self, reader: &mut BitReader) -> Result<(), Error> {
        let layout = &self.layout;
        let (count_bits, length_bits, order_bits) =
            if layout.sequence == Sequence::Short { (1, 4, 3) } else { (2, 6, 5) };
        for window in 0..layout.windows() {
            let count = reader.read(count_bits);
            let fine = count > 0 && reader.read_flag();
            let mut end = layout.starts.len() - 1;
            for _ in 0..count {
                let start = end.saturating_sub(reader.read(length_bits) as usize);
                let order = reader.read(order_bits) as usize;
                if order > MAX_ORDER {
                    return Err(Error::Invalid);
                }
                let mut filter = Filter { fine, order, ..Filter::EMPTY };
                if order > 0 {
                    filter.downwards = reader.read_flag();
                    let bits = 3 + fine as u32 - reader.read(1);
                    for reflection in &mut filter.reflections[..order] {
                        *reflection = ((reader.read(bits) << (32 - bits)) as i32 >> (32 - bits)) as i8;
                    }
                }
                let line = |band: usize| layout.starts[band.min(layout.shaped).min(layout.bands)];
                let first = (window * FRAME / 8) as u16;
                (filter.start, filter.end) = (first + line(start), first + line(end));
                end = start;
                if order > 0 && filter.start < filter.end {
                    self.filters[self.filter_count] = filter;
                    self.filter_count += 1;
                }
            }
        }
        Ok(())
    }

    fn read_spectrum(&self, reader: &mut BitReader, spectrum: &mut [i32; FRAME]) {
        // Within a group, the windows are interleaved by band.
        let mut window = 0;
        while window < self.layout.windows() {
            let group = self.layout.group[window];
            let end = (window..self.layout.windows()).find(|w| self.layout.group[*w] != group);
            let end = end.unwrap_or(self.layout.windows());
            for band in 0..self.layout.bands {
                let book = self.books[self.layout.index(window, band)];
                if (1..=ESCAPE).contains(&book) {
                    for window in window..end {
                        read_band(reader, book, &mut spectrum[self.layout.lines(window, band)]);
                    }
                }
            }
            window = end;
        }
    }
}

/// Peaks sent apart from the lines: how much to add to which line.
struct Pulses {
    count: usize,
    pulses: [(usize, i32); 4],
}

fn read_band(reader: &mut BitReader, book: u8, lines: &mut [i32]) {
    let codebook = &SPECTRAL[book as usize - 1];
    match book {
        1 | 2 => read_lines::<4>(reader, codebook, lines, |_, value| value),
        3 | 4 => read_lines::<4>(reader, codebook, lines, read_sign),
        5 | 6 => read_lines::<2>(reader, codebook, lines, |_, value| value),
        7..ESCAPE => read_lines::<2>(reader, codebook, lines, read_sign),
        _ => {
            for pair in lines.as_chunks_mut::<2>().0 {
                read_lines::<2>(reader, codebook, pair, read_sign);
                for value in pair {
                    match *value {
                        16 => *value = read_escape(reader),
                        -16 => *value = -read_escape(reader),
                        _ => {}
                    }
                }
            }
        }
    }
}

/// `N` lines for each code. The signs that are not in the codebook follow the code.
#[inline(always)]
fn read_lines<const N: usize>(
    reader: &mut BitReader,
    codebook: &Codebook,
    lines: &mut [i32],
    sign: impl Fn(&mut BitReader, i32) -> i32,
) {
    let bits = 16 / N as u32;
    for lines in lines.as_chunks_mut::<N>().0 {
        let mut symbol = (codebook.read(reader) as i32) << 16;
        for line in lines {
            *line = sign(reader, symbol >> (32 - bits));
            symbol <<= bits;
        }
    }
}

/// The bit is in the reader already: a code leaves enough of them.
#[inline(always)]
fn read_sign(reader: &mut BitReader, value: i32) -> i32 {
    if value == 0 {
        0
    } else if reader.next_sign() {
        -value
    } else {
        value
    }
}

/// A value over 15: its number of bits in unary, then its bits below the first one.
fn read_escape(reader: &mut BitReader) -> i32 {
    // At most 8191. A damaged stream could ask for more.
    let bits = 4 + (!reader.peek()).leading_zeros().min(8);
    reader.skip(bits - 3);
    1 << bits | reader.read(bits) as i32
}
