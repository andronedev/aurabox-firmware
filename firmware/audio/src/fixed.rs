//! Fixed-point arithmetic, on the multiplications of the ARM926.

/// `sum + a * b / 2^16`, rounded down.
#[cfg(not(target_arch = "arm"))]
#[inline(always)]
pub fn mul_add16(sum: i32, a: i32, b: i16) -> i32 {
    sum + ((a as i64 * b as i64) >> 16) as i32
}

/// `sum + a * b / 2^16`, rounded down.
///
/// The compiler makes four instructions of the version above, and SMLAWB is one.
#[cfg(target_arch = "arm")]
#[inline(always)]
pub fn mul_add16(sum: i32, a: i32, b: i16) -> i32 {
    let result;
    // SAFETY: only touches its registers. The target has the instruction: it is an ARMv5TE.
    unsafe {
        core::arch::asm!(
            "smlawb {result}, {a}, {b}, {sum}",
            a = in(reg) a, b = in(reg) b as i32, sum = in(reg) sum, result = lateout(reg) result,
            options(pure, nomem, nostack)
        );
    }
    result
}

/// `a * b / 2^16`, rounded down.
#[inline(always)]
pub fn mul16(a: i32, b: i16) -> i32 {
    mul_add16(0, a, b)
}

/// `a * b / 2^32`, rounded down.
#[inline(always)]
pub fn mul32(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) >> 32) as i32
}

#[inline(always)]
pub fn saturate16(value: i32) -> i16 {
    value.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// Mathematics for the tables, which are all computed at build time.
pub mod table {
    use core::f64::consts::PI;

    pub const fn sin(angle: f64) -> f64 {
        let mut x = angle % (2.0 * PI);
        if x > PI {
            x -= 2.0 * PI;
        } else if x < -PI {
            x += 2.0 * PI;
        }
        let (mut term, mut sum, mut n) = (x, x, 1);
        while n < 30 {
            term *= -x * x / ((n + 1) * (n + 2)) as f64;
            sum += term;
            n += 2;
        }
        sum
    }

    pub const fn cos(angle: f64) -> f64 {
        sin(angle + PI / 2.0)
    }

    /// For positive values.
    pub const fn sqrt(value: f64) -> f64 {
        let (mut root, mut i) = (if value > 1.0 { value } else { 1.0 }, 0);
        while i < 60 {
            root = (root + value / root) / 2.0;
            i += 1;
        }
        root
    }

    /// `value^(4/3)`.
    pub const fn power_4_3(value: u32) -> f64 {
        let value = value as f64;
        let (mut root, mut i) = (if value > 1.0 { value } else { 1.0 }, 0);
        while i < 60 {
            root = (2.0 * root + value / (root * root)) / 3.0;
            i += 1;
        }
        value * root
    }

    pub const fn round(value: f64) -> i64 {
        (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i64
    }

    /// `value * 2^bits`, which has to fit 16 bits.
    pub const fn q16(value: f64, bits: u32) -> i16 {
        let scaled = round(value * (1u64 << bits) as f64);
        assert!(scaled >= i16::MIN as i64 && scaled <= i16::MAX as i64);
        scaled as i16
    }

    /// `value * 2^15`, 1 being the closest thing that fits.
    pub const fn q15(value: f64) -> i16 {
        let scaled = round(value * 32_768.0);
        if scaled == 32_768 { i16::MAX } else { q16(value, 15) }
    }
}
