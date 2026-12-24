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

    pub const fn round(value: f64) -> i64 {
        (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i64
    }

    /// `value * 2^bits`, which has to fit 16 bits.
    pub const fn q16(value: f64, bits: u32) -> i16 {
        let scaled = round(value * (1u64 << bits) as f64);
        assert!(scaled >= i16::MIN as i64 && scaled <= i16::MAX as i64);
        scaled as i16
    }
}
