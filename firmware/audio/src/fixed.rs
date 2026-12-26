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

/// Far smaller than what the compiler brings. `by` stays under `2^31`.
#[inline(never)]
pub fn divide(value: u64, by: u32) -> u64 {
    let (high, mut low) = ((value >> 32) as u32, value as u32);
    let mut rest = high % by;
    for _ in 0..32 {
        rest = rest << 1 | low >> 31;
        low <<= 1;
        if rest >= by {
            rest -= by;
            low |= 1;
        }
    }
    u64::from(high / by) << 32 | u64::from(low)
}

/// The integer square root, one bit at a time as well.
#[inline(never)]
#[cfg_attr(target_arch = "arm", instruction_set(arm::t32))]
pub fn square_root(value: u64) -> u32 {
    let mut root = 0u32;
    for bit in (0..32).rev() {
        let next = root | 1 << bit;
        if u64::from(next) * u64::from(next) <= value {
            root = next;
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_division_is_the_real_one() {
        for value in [0, 1, 99, 1 << 31, (44_100 << 32) + 7, u64::MAX, 0x1234_5678_9ABC_DEF0] {
            for by in [1, 3, 48_000, 1 << 14, i32::MAX as u32] {
                assert_eq!(divide(value, by), value / u64::from(by), "{value} / {by}");
            }
            assert_eq!(u64::from(square_root(value)), value.isqrt(), "{value}");
        }
    }
}
