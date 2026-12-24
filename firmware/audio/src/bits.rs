/// Reads bits from the most significant one. Past the end it gives zeros, and says so.
pub struct BitReader<'a> {
    data: &'a [u8],
    next: usize,
    /// The bits to come, from the top.
    cache: u32,
    cached: u32,
}

impl<'a> BitReader<'a> {
    /// The most bits `peek` guarantees and `read` accepts.
    pub const MAX: u32 = 25;

    pub fn new(data: &'a [u8]) -> Self {
        Self { data, next: 0, cache: 0, cached: 0 }
    }

    /// The next bits from the top of the word, `MAX` of them at least.
    #[inline(always)]
    pub fn peek(&mut self) -> u32 {
        while self.cached < Self::MAX {
            let byte = self.data.get(self.next).copied().unwrap_or(0);
            self.next += 1;
            self.cached += 8;
            self.cache |= (byte as u32) << (32 - self.cached);
        }
        self.cache
    }

    /// At most what the last `peek` has shown.
    #[inline(always)]
    pub fn skip(&mut self, count: u32) {
        self.cache <<= count;
        self.cached -= count;
    }

    #[inline(always)]
    pub fn read(&mut self, count: u32) -> u32 {
        // Two shifts, for a count of 0.
        let value = self.peek() >> 1 >> (31 - count);
        self.skip(count);
        value
    }

    /// In bits, from the start of the data.
    pub fn position(&self) -> usize {
        self.next * 8 - self.cached as usize
    }
}
