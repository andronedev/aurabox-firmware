//! SBC as the specification writes it, in floating point and as slow as it comes.
use std::f64::consts::PI;

/// The window coefficients of the specification, whose signs flip every `2 * bands`.
const C4: [f64; 21] = [
    0.0,
    5.36548976e-4,
    1.49188357e-3,
    2.73370904e-3,
    3.83720193e-3,
    3.89205149e-3,
    1.86581691e-3,
    -3.06012286e-3,
    1.09137620e-2,
    2.04385087e-2,
    2.88757392e-2,
    3.21939290e-2,
    2.58767811e-2,
    6.13245186e-3,
    -2.88217274e-2,
    -7.76463494e-2,
    1.35593274e-1,
    1.94987841e-1,
    2.46636662e-1,
    2.81828203e-1,
    2.94315332e-1,
];
const C8: [f64; 41] = [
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
    5.65949473e-3,
    8.02941163e-3,
    1.04584443e-2,
    1.27472335e-2,
    1.46525263e-2,
    1.59045603e-2,
    1.62208471e-2,
    1.53184106e-2,
    1.29371806e-2,
    8.85757540e-3,
    2.92408442e-3,
    -4.91578024e-3,
    -1.46404076e-2,
    -2.61098752e-2,
    -3.90751381e-2,
    -5.31873032e-2,
    6.79989431e-2,
    8.29847578e-2,
    9.75753918e-2,
    1.11196689e-1,
    1.23264548e-1,
    1.33264415e-1,
    1.40753505e-1,
    1.45389847e-1,
    1.46955068e-1,
];

pub struct Reference {
    v: [Vec<f64>; 2],
}

struct Bits<'a>(&'a [u8], usize);

impl Bits<'_> {
    fn read(&mut self, count: usize) -> i64 {
        (0..count).fold(0, |value, _| {
            let bit = self.0[self.1 / 8] >> (7 - self.1 % 8) & 1;
            self.1 += 1;
            value << 1 | bit as i64
        })
    }
}

impl Reference {
    pub fn new() -> Self {
        Self { v: [vec![0.0; 160], vec![0.0; 160]] }
    }

    /// The mix of the channels, neither rounded nor clipped.
    pub fn decode(&mut self, frame: &[u8]) -> Vec<f64> {
        let mut bits = Bits(frame, 8);
        let rate = bits.read(2) as usize;
        let blocks = 4 * (bits.read(2) as usize + 1);
        let mode = bits.read(2);
        let snr = bits.read(1) == 1;
        let bands = 4 * (bits.read(1) as usize + 1);
        let bitpool = bits.read(8);
        bits.read(8);
        let channels = if mode == 0 { 1 } else { 2 };
        let joint: Vec<bool> = (0..bands).map(|_| mode == 3 && bits.read(1) == 1).collect();
        let scales: Vec<Vec<i64>> = (0..channels).map(|_| (0..bands).map(|_| bits.read(4)).collect()).collect();
        let need = |ch: usize, sb: usize| {
            let scale = scales[ch][sb];
            if snr {
                return scale;
            }
            let offset = match (bands, sb) {
                (4, 0) => [-1, -2, -2, -2][rate],
                (4, 3) => [0, 1, 1, 1][rate],
                (8, 0) => [-2, -3, -4, -4][rate],
                (8, 6) => [0, 1, 1, 1][rate],
                (8, 7) => [1, 2, 2, 2][rate],
                _ => 0,
            };
            match scale - offset {
                _ if scale == 0 => -5,
                loudness if loudness > 0 => loudness / 2,
                loudness => loudness,
            }
        };
        let mut allocated = vec![vec![0; bands]; channels];
        let pools: Vec<Vec<usize>> =
            if mode < 2 { (0..channels).map(|ch| vec![ch]).collect() } else { vec![vec![0, 1]] };
        for pool in pools {
            let order: Vec<(usize, usize)> = (0..bands).flat_map(|sb| pool.iter().map(move |ch| (*ch, sb))).collect();
            let (mut count, mut in_slice) = (0, 0);
            let mut slice = order.iter().map(|&(ch, sb)| need(ch, sb)).max().unwrap() + 1;
            loop {
                slice -= 1;
                count += in_slice;
                in_slice = 0;
                for &(ch, sb) in &order {
                    if need(ch, sb) > slice + 1 && need(ch, sb) < slice + 16 {
                        in_slice += 1;
                    } else if need(ch, sb) == slice + 1 {
                        in_slice += 2;
                    }
                }
                if count + in_slice >= bitpool {
                    break;
                }
            }
            if count + in_slice == bitpool {
                count += in_slice;
                slice -= 1;
            }
            for &(ch, sb) in &order {
                allocated[ch][sb] = if need(ch, sb) < slice + 2 { 0 } else { (need(ch, sb) - slice).min(16) as usize };
            }
            for &(ch, sb) in &order {
                if count >= bitpool {
                    break;
                }
                if (2..16).contains(&allocated[ch][sb]) {
                    allocated[ch][sb] += 1;
                    count += 1;
                } else if need(ch, sb) == slice + 1 && bitpool > count + 1 {
                    allocated[ch][sb] = 2;
                    count += 2;
                }
            }
            for &(ch, sb) in &order {
                if count >= bitpool {
                    break;
                }
                if allocated[ch][sb] < 16 {
                    allocated[ch][sb] += 1;
                    count += 1;
                }
            }
        }

        let mut out = vec![0.0; blocks * bands];
        for block in 0..blocks {
            let mut samples = vec![vec![0.0; bands]; channels];
            for ch in 0..channels {
                for sb in 0..bands {
                    let width = allocated[ch][sb];
                    if width > 0 {
                        let levels = (1i64 << width) as f64 - 1.0;
                        let sample = bits.read(width) as f64;
                        // Encoders can only send 0 in a single bit, which is silence.
                        if width == 1 {
                            continue;
                        }
                        samples[ch][sb] = 2f64.powi(scales[ch][sb] as i32 + 1) * ((sample * 2.0 + 1.0) / levels - 1.0);
                    }
                }
            }
            for sb in 0..bands {
                if joint[sb] {
                    let (middle, side) = (samples[0][sb], samples[1][sb]);
                    (samples[0][sb], samples[1][sb]) = (middle + side, middle - side);
                }
            }
            for ch in 0..channels {
                let v = &mut self.v[ch];
                v.truncate(18 * bands);
                v.splice(0..0, vec![0.0; 2 * bands]);
                for i in 0..2 * bands {
                    v[i] = (0..bands)
                        .map(|k| {
                            let angle = (i + bands / 2) as f64 * (2 * k + 1) as f64 * PI / (2 * bands) as f64;
                            angle.cos() * samples[ch][k]
                        })
                        .sum();
                }
                let d = |n: usize| {
                    let table: &[f64] = if bands == 8 { &C8 } else { &C4 };
                    let half = 5 * bands;
                    // Mirrored on the prototype, whose own signs alternate the same way.
                    let sign = |n: usize| if n / (2 * bands) % 2 == 1 { -1.0 } else { 1.0 };
                    let c = if n <= half { table[n] } else { sign(n) * sign(10 * bands - n) * table[10 * bands - n] };
                    -(bands as f64) * c
                };
                for j in 0..bands {
                    for i in 0..5 {
                        out[block * bands + j] += (v[i * 4 * bands + j] * d(i * 2 * bands + j)
                            + v[i * 4 * bands + 3 * bands + j] * d(i * 2 * bands + bands + j))
                            / channels as f64;
                    }
                }
            }
        }
        out
    }
}
