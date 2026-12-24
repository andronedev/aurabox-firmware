//! SBC, the codec every A2DP device has: section 12 of the A2DP specification.
//!
//! The filterbank is linear, so the two channels are mixed before it and it runs once.

use crate::bits::BitReader;
use crate::fixed::table::{cos, q16};
use crate::fixed::{mul_add16, mul16, mul32, saturate16};
use crate::{Decoded, Error};

const SYNC: u8 = 0x9C;
const MAX_BANDS: usize = 8;
const MAX_BLOCKS: usize = 16;
pub const MAX_SAMPLES: usize = MAX_BANDS * MAX_BLOCKS;

/// Blocks the synthesis window covers.
const SPAN: usize = 10;

/// What a block of samples needs from one subband of one channel.
#[derive(Clone, Copy)]
struct Band {
    /// 0 when the band is silent.
    bits: u32,
    /// From a sample of `bits` bits, moved to the top, to a subband sample.
    step: i32,
}

pub struct Decoder {
    /// The cosine transforms of the last blocks, oldest first, with 10 fractional bits: `SPAN - 1`
    /// from the last frame, then those of the frame being decoded.
    history: [i32; MAX_BANDS * (SPAN - 1 + MAX_BLOCKS)],
    /// Subbands of the last frame: with another number of them, the history means nothing.
    bands: usize,
}

impl Decoder {
    pub const fn new() -> Self {
        Self { history: [0; MAX_BANDS * (SPAN - 1 + MAX_BLOCKS)], bands: 0 }
    }

    /// Forgets the past, before a stream that does not follow the last one.
    pub fn reset(&mut self) {
        self.bands = 0;
    }

    /// Decodes the frame at the start of `frame`. A packet holds several: go on after `consumed`.
    /// `MAX_SAMPLES` of output are always enough.
    pub fn decode(&mut self, frame: &[u8], out: &mut [i16]) -> Result<Decoded, Error> {
        let header = Header::parse(frame)?;
        let frame = frame.get(..header.frame_length()).ok_or(Error::Truncated)?;
        let samples = header.bands * header.blocks;
        let out = out.get_mut(..samples).ok_or(Error::OutputTooSmall)?;

        let mut reader = BitReader::new(&frame[Header::LENGTH..]);
        let mut joint = 0;
        if header.mode == Mode::Joint {
            joint = reader.read(header.bands as u32) << (MAX_BANDS - header.bands);
        }
        let mut scales = [[0; MAX_BANDS]; 2];
        for scales in &mut scales[..header.channels()] {
            for scale in &mut scales[..header.bands] {
                *scale = reader.read(4) as i32;
            }
        }
        if checksum(frame, reader.position()) != frame[3] {
            return Err(Error::Checksum);
        }

        let bits = header.allocate(&scales);
        let mut bands = [[Band { bits: 0, step: 0 }; MAX_BANDS]; 2];
        for (channel, bands) in bands.iter_mut().enumerate() {
            for (i, band) in bands.iter_mut().enumerate() {
                band.bits = bits[channel][i];
                let step = STEPS[band.bits as usize] >> (15 - scales[channel][i]);
                // Left is middle + side and right is middle - side: the mix is the middle.
                band.step = match (header.mode, joint << i & 0x80 != 0) {
                    (Mode::Mono, _) => step,
                    (_, true) => [step, 0][channel],
                    (_, false) => step >> 1,
                };
            }
        }

        if self.bands != header.bands {
            self.history.fill(0);
            self.bands = header.bands;
        }
        let bands = &bands[..header.channels()];
        if header.bands == 8 {
            synthesize(&mut self.history, &mut reader, bands, out, transform_8, &WINDOW_8);
        } else {
            synthesize(&mut self.history, &mut reader, bands, out, transform_4, &WINDOW_4);
        }
        Ok(Decoded { consumed: frame.len(), samples, sample_rate: SAMPLE_RATES[header.rate] })
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-8 of the start of the frame, up to a position that may be in the middle of a byte. The
/// first and the last bytes of the header are not covered.
fn checksum(frame: &[u8], end: usize) -> u8 {
    let mut crc = 0x0F;
    for i in (8..24).chain(32..32 + end) {
        let bit = frame[i / 8] >> (7 - i % 8) & 1;
        crc = crc << 1 ^ if crc >> 7 != bit { 0x1D } else { 0 };
    }
    crc
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Mono,
    Dual,
    Stereo,
    Joint,
}

struct Header {
    /// Index in `SAMPLE_RATES`.
    rate: usize,
    blocks: usize,
    mode: Mode,
    loudness: bool,
    bands: usize,
    bitpool: i32,
}

const SAMPLE_RATES: [u32; 4] = [16_000, 32_000, 44_100, 48_000];

impl Header {
    /// With the checksum.
    const LENGTH: usize = 4;

    fn parse(frame: &[u8]) -> Result<Self, Error> {
        let &[sync, format, bitpool, _] = frame.first_chunk().ok_or(Error::Truncated)?;
        let header = Self {
            rate: (format >> 6) as usize,
            blocks: 4 * ((format >> 4 & 3) as usize + 1),
            mode: [Mode::Mono, Mode::Dual, Mode::Stereo, Mode::Joint][(format >> 2 & 3) as usize],
            loudness: format & 2 == 0,
            bands: if format & 1 == 1 { 8 } else { 4 },
            bitpool: bitpool as i32,
        };
        // No subband takes more than 16 bits.
        let most = 16 * header.bands * header.pooled();
        if sync != SYNC || bitpool < 2 || bitpool as usize > most { Err(Error::Invalid) } else { Ok(header) }
    }

    fn channels(&self) -> usize {
        if self.mode == Mode::Mono { 1 } else { 2 }
    }

    /// Channels that share one bitpool.
    fn pooled(&self) -> usize {
        if matches!(self.mode, Mode::Stereo | Mode::Joint) { 2 } else { 1 }
    }

    fn frame_length(&self) -> usize {
        let joint = if self.mode == Mode::Joint { self.bands } else { 0 };
        let samples = self.blocks * self.bitpool as usize * self.channels() / self.pooled();
        Self::LENGTH + self.bands * self.channels() / 2 + (joint + samples).div_ceil(8)
    }

    /// The bits of a sample in each subband of each channel, as the encoder has shared them out.
    fn allocate(&self, scales: &[[i32; MAX_BANDS]; 2]) -> [[u32; MAX_BANDS]; 2] {
        let mut bits = [[0; MAX_BANDS]; 2];
        let pooled = self.pooled();
        for first in (0..self.channels()).step_by(pooled) {
            // A pool serves the first subband of each of its channels, then the second one...
            let mut needs = [0; 2 * MAX_BANDS];
            let needs = &mut needs[..self.bands * pooled];
            for (i, need) in needs.iter_mut().enumerate() {
                *need = self.need(scales[first + i % pooled][i / pooled], i / pooled);
            }
            for (i, given) in share(needs, self.bitpool).into_iter().take(needs.len()).enumerate() {
                bits[first + i % pooled][i / pooled] = given as u32;
            }
        }
        bits
    }

    fn need(&self, scale: i32, band: usize) -> i32 {
        if !self.loudness {
            return scale;
        }
        if scale == 0 {
            return -5;
        }
        let offset = if self.bands == 8 { OFFSETS_8[self.rate][band] } else { OFFSETS_4[self.rate][band] };
        let loudness = scale - offset as i32;
        if loudness > 0 { loudness / 2 } else { loudness }
    }
}

fn share(needs: &[i32], pool: i32) -> [i32; 2 * MAX_BANDS] {
    let given = |need: i32, slice: i32| if need < slice + 2 { 0 } else { (need - slice).min(16) };
    let total = |slice| needs.iter().fold(0, |sum, need| sum + given(*need, slice));
    let mut slice = 15;
    let mut left = pool;
    // Once every subband has its 16 bits, the slice can go down for ever.
    while slice > -32 {
        let after = pool - total(slice - 1);
        if after < 0 {
            break;
        }
        left = after;
        slice -= 1;
    }

    let mut bits = [0; 2 * MAX_BANDS];
    for (bits, need) in bits.iter_mut().zip(needs) {
        *bits = given(*need, slice);
        let more = match *bits {
            0 if *need == slice + 1 => 2,
            2..16 => 1,
            _ => continue,
        };
        if more <= left {
            *bits += more;
            left -= more;
        }
    }
    for bits in &mut bits[..needs.len()] {
        if left > 0 && *bits < 16 {
            *bits += 1;
            left -= 1;
        }
    }
    bits
}

const OFFSETS_4: [[i8; 4]; 4] = [[-1, 0, 0, 0], [-2, 0, 0, 1], [-2, 0, 0, 1], [-2, 0, 0, 1]];
const OFFSETS_8: [[i8; 8]; 4] =
    [[-2, 0, 0, 0, 0, 0, 0, 1], [-3, 0, 0, 0, 0, 0, 1, 2], [-4, 0, 0, 0, 0, 0, 1, 2], [-4, 0, 0, 0, 0, 0, 1, 2]];

/// For each number of bits, `2^29` corrected for the `2^bits - 1` levels of a sample. The leftover
/// of a pool can end up as a single bit, which is always 0 and means silence.
static STEPS: [i32; 17] = {
    let mut steps = [0; 17];
    let mut bits = 2;
    while bits <= 16 {
        let levels = (1i64 << bits) - 1;
        steps[bits] = (((1i64 << (29 + bits)) + levels / 2) / levels) as i32;
        bits += 1;
    }
    steps
};

fn synthesize<const M: usize>(
    history: &mut [i32],
    reader: &mut BitReader,
    channels: &[[Band; MAX_BANDS]],
    out: &mut [i16],
    transform: impl Fn([i32; M]) -> [i32; M],
    window: &Window<M>,
) {
    let blocks = out.len() / M;
    let history = history.as_chunks_mut().0;
    for block in &mut history[SPAN - 1..SPAN - 1 + blocks] {
        let mut samples = [0; M];
        for bands in channels {
            for (sample, band) in samples.iter_mut().zip(bands) {
                if band.bits > 0 {
                    // Twice the sample, centred, from -2^bits to 2^bits.
                    let centred = 2 * reader.read_inline(band.bits) as i32 + 2 - (1 << band.bits);
                    *sample += mul32(centred << (30 - band.bits), band.step);
                }
            }
        }
        *block = transform(samples);
    }
    for (span, out) in history.windows(SPAN).zip(out.as_chunks_mut().0) {
        if let Some(span) = span.first_chunk() {
            window.apply(span, out);
        }
    }
    history.copy_within(blocks..blocks + SPAN - 1, 0);
}

/// `cos(n * pi / 16)`, with 15 fractional bits. The first one, 1, does not fit and is not used.
const C: [i16; 8] = {
    let mut cosines = [0; 8];
    let mut n = 1;
    while n < 8 {
        cosines[n] = q16(cos(n as f64 * core::f64::consts::PI / 16.0), 15);
        n += 1;
    }
    cosines
};

/// `X[n] = sum of S[k] * cos(n * (2k + 1) * pi / 16)`, halved: all that the matrixing of the
/// specification computes, up to signs.
fn transform_8(s: [i32; 8]) -> [i32; 8] {
    let sums = [s[0] + s[7], s[1] + s[6], s[2] + s[5], s[3] + s[4]];
    let differences = [s[0] - s[7], s[1] - s[6], s[2] - s[5], s[3] - s[4]];
    let odd = |cosines: [i16; 4]| differences.iter().zip(cosines).fold(0, |sum, (a, c)| mul_add16(sum, *a, c));
    let [even_0, even_2, even_4, even_6] = transform_4(sums);
    [
        even_0,
        odd([C[1], C[3], C[5], C[7]]),
        even_2,
        odd([C[3], -C[7], -C[1], -C[5]]),
        even_4,
        odd([C[5], -C[1], C[7], C[3]]),
        even_6,
        odd([C[7], -C[5], C[3], -C[1]]),
    ]
}

fn transform_4(s: [i32; 4]) -> [i32; 4] {
    let (outer, inner) = (s[0] + s[3], s[1] + s[2]);
    let (a, b) = (s[0] - s[3], s[1] - s[2]);
    [
        (outer + inner) >> 1,
        mul_add16(mul16(a, C[2]), b, C[6]),
        mul16(outer - inner, C[4]),
        mul_add16(mul16(a, C[6]), b, -C[2]),
    ]
}

/// The synthesis window, arranged by output sample.
struct Window<const M: usize>([Taps; M]);

static WINDOW_4: Window<4> = Window::new(&[
    0.0,
    5.36548976e-4,
    1.49188357e-3,
    2.73370904e-3,
    3.83720193e-3,
    3.89205149e-3,
    1.86581691e-3,
    -3.06012286e-3,
    -1.09137620e-2,
    -2.04385087e-2,
    -2.88757392e-2,
    -3.21939290e-2,
    -2.58767811e-2,
    -6.13245186e-3,
    2.88217274e-2,
    7.76463494e-2,
    1.35593274e-1,
    1.94987841e-1,
    2.46636662e-1,
    2.81828203e-1,
    2.94315332e-1,
]);

static WINDOW_8: Window<8> = Window::new(&[
    0.0,
    1.56575398e-4,
    3.43256425e-4,
    5.54620202e-4,
    8.23919506e-4,
    1.13992507e-3,
    1.47640169e-3,
    1.78371725e-3,
    2.01182542e-3,
    2.10371989e-3,
    1.99454554e-3,
    1.61656283e-3,
    9.02154502e-4,
    -1.78805361e-4,
    -1.64973098e-3,
    -3.49717454e-3,
    -5.65949473e-3,
    -8.02941163e-3,
    -1.04584443e-2,
    -1.27472335e-2,
    -1.46525263e-2,
    -1.59045603e-2,
    -1.62208471e-2,
    -1.53184106e-2,
    -1.29371806e-2,
    -8.85757540e-3,
    -2.92408442e-3,
    4.91578024e-3,
    1.46404076e-2,
    2.61098752e-2,
    3.90751381e-2,
    5.31873032e-2,
    6.79989431e-2,
    8.29847578e-2,
    9.75753918e-2,
    1.11196689e-1,
    1.23264548e-1,
    1.33264415e-1,
    1.40753505e-1,
    1.45389847e-1,
    1.46955068e-1,
]);

/// One output sample takes one value from each block of the span: always the same one from the
/// blocks of even age, and another one from those of odd age.
#[derive(Clone, Copy)]
struct Taps {
    even: usize,
    odd: usize,
    /// From the oldest block, with 14 fractional bits and the sign of the value to take.
    weights: [i16; SPAN],
}

impl<const M: usize> Window<M> {
    /// From the first half of the prototype filter: the other half mirrors it.
    const fn new(prototype: &[f64]) -> Self {
        let mut taps = [Taps { even: 0, odd: 0, weights: [0; SPAN] }; M];
        let mut j = 0;
        while j < M {
            let (even, even_sign) = Self::matrixing(j);
            let (odd, odd_sign) = Self::matrixing(j + M);
            let mut age = 0;
            while age < SPAN {
                let n = age * M + j;
                let mirrored = if n > SPAN * M / 2 { SPAN * M - n } else { n };
                // The specification flips every other pair of blocks.
                let flip = if (n / (2 * M)) % 2 == 1 { -1.0 } else { 1.0 };
                let sign = if age % 2 == 0 { even_sign } else { odd_sign };
                taps[j].weights[SPAN - 1 - age] = q16(-(M as f64) * flip * sign * prototype[mirrored], 14);
                age += 1;
            }
            taps[j].even = even;
            taps[j].odd = odd;
            j += 1;
        }
        Self(taps)
    }

    /// The matrixing gives `cos((i + M / 2) * (2k + 1) * pi / 2M)`: which output of the transform
    /// that is, and its sign.
    const fn matrixing(i: usize) -> (usize, f64) {
        let n = i + M / 2;
        if n < M {
            (n, 1.0)
        } else if n == M {
            (0, 0.0)
        } else if n <= 2 * M {
            (2 * M - n, -1.0)
        } else {
            (n - 2 * M, -1.0)
        }
    }

    #[inline(always)]
    fn apply(&self, span: &[[i32; M]; SPAN], out: &mut [i16; M]) {
        for (taps, out) in self.0.iter().zip(out) {
            let mut sum = 1 << 7;
            for (pair, weights) in span.as_chunks().0.iter().zip(taps.weights.as_chunks().0) {
                let [older, newer]: &[[i32; M]; 2] = pair;
                let [odd, even]: [i16; 2] = *weights;
                sum = mul_add16(sum, older[taps.odd % M], odd);
                sum = mul_add16(sum, newer[taps.even % M], even);
            }
            *out = saturate16(sum >> 8);
        }
    }
}
