//! Two soft notes that say the box is on.

/// A fourth and a fifth above each other: G5 then C6, in 65536ths of a turn per sample.
const NOTES: [u32; 2] = [1_165, 1_555];
const NOTE: u32 = 9_000;
const PEAK: i32 = 1_600;
pub const LENGTH: u32 = 3 * NOTE;

/// The `i`th sample at 44.1 kHz, or nothing after the end.
#[cfg_attr(target_arch = "arm", instruction_set(arm::t32))]
pub fn sample(i: u32) -> Option<i16> {
    if i >= LENGTH {
        return None;
    }
    let voice = |start: u32, step: u32| {
        let Some(age) = i.checked_sub(start) else { return 0 };
        let attack = age.min(256) as i32;
        let left = (2 * NOTE).saturating_sub(age) as i32;
        // Square of a line: close to the way a bell dies away.
        let decay = (left * 256 / (2 * NOTE as i32)).pow(2) >> 8;
        sine(age * step) * PEAK / 32_768 * attack / 256 * decay / 256
    };
    Some((voice(0, NOTES[0]) + voice(NOTE, NOTES[1])) as i16)
}

/// The alarm: the same notes, every two seconds, from as soft as the start to seven times that.
#[cfg_attr(target_arch = "arm", instruction_set(arm::t32))]
pub fn ring(i: u32, level: u32) -> i16 {
    const LOUDER: [i16; 4] = [1, 2, 4, 7];
    let note = sample(i % (2 * 44_100)).unwrap_or(0);
    note.saturating_mul(LOUDER[level.clamp(1, 4) as usize - 1])
}

/// Sine of a phase in 65536ths of a turn, from a parabola corrected once: 0.1 % off.
fn sine(phase: u32) -> i32 {
    let x = phase as i16 as i32;
    let y = ((x * (32_768 - x.abs())) >> 13).clamp(-32_768, 32_767);
    y + (((y * y.abs() / 32_768 - y) * 7_373) >> 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_soft_and_starts_and_ends_at_rest() {
        let samples: Vec<i16> = (0..).map_while(sample).collect();
        assert_eq!(samples.len(), LENGTH as usize);
        assert_eq!((samples[0], samples[LENGTH as usize - 1]), (0, 0));
        let peak = samples.iter().map(|sample| sample.unsigned_abs()).max();
        assert!(peak > Some(1_000) && peak < Some(3_000), "{peak:?}");
        let step = samples.windows(2).map(|pair| pair[0].abs_diff(pair[1])).max();
        assert!(step < Some(600), "{step:?}");
    }

    #[test]
    fn the_sine_is_one() {
        for phase in (0..65_536).step_by(97) {
            let exact = (f64::from(phase) * core::f64::consts::TAU / 65_536.0).sin() * 32_768.0;
            assert!((f64::from(sine(phase)) - exact).abs() < 60.0, "{phase}: {} {exact}", sine(phase));
        }
    }
}
