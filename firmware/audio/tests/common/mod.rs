//! Shared by the tests: random numbers that are the same at each run, and a measure of quality.
#![allow(dead_code)]

/// SplitMix64.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ mixed >> 31
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.next() as u8).collect()
    }
}

/// In decibels, against a reference on the scale of 16-bit samples.
pub fn snr(reference: &[f64], decoded: &[i16]) -> f64 {
    assert_eq!(reference.len(), decoded.len());
    let signal: f64 = reference.iter().map(|x| x * x).sum();
    let noise: f64 = reference.iter().zip(decoded).map(|(x, y)| (x - *y as f64).powi(2)).sum();
    10.0 * (signal / noise.max(1e-9)).log10()
}

/// The mono mix of interleaved little-endian 16-bit samples.
pub fn mono(pcm: &[u8], channels: usize) -> Vec<f64> {
    let samples: Vec<f64> = pcm.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]]) as f64).collect();
    samples.chunks_exact(channels).map(|x| x.iter().sum::<f64>() / channels as f64).collect()
}
