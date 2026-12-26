//! Buttons, plug, battery and temperature.

use sensors::{BUTTONS, Button};

use crate::pins::BANKS;
use crate::registers::{CLOCKS, modify, read};

const PINS_19_AND_42: usize = 0x40_0098;
const PINS_20_21_AND_24: usize = 0x40_009C;
const PINS_0_TO_31: usize = 0x40_00BC;

/// High when the box is plugged in, as the original firmware reads it (`0x803510`).
pub fn plugged_in() -> bool {
    read(PINS_19_AND_42) >> 23 & 1 == 1
}

/// Makes the buttons inputs. USB boot has done it, but a start on battery has not.
pub fn prepare_buttons() {
    let pins = BUTTONS.iter().filter(|button| button.gpio != 20).fold(0, |pins, button| pins | 1 << button.gpio);
    modify(BANKS[0].input, 0, pins);
}

/// One bit per button, in the order of `BUTTONS`.
pub fn pressed_buttons() -> u8 {
    let is_pressed = |button: Button| {
        let bank = if button.gpio == 20 { PINS_20_21_AND_24 } else { PINS_0_TO_31 };
        (read(bank) >> button.gpio & 1 == 1) == button.pressed
    };
    BUTTONS.iter().enumerate().fold(0, |mask, (i, button)| mask | u8::from(is_pressed(*button)) << i)
}

const CONVERTER_START: usize = 0x40_0064;
const CONVERTER_RESULT: usize = 0x40_0070;
const CONVERTER_INPUTS: usize = 0x40_0094;
const CONVERTER_DONE: u32 = 1 << 30;

/// The slow converter of the battery and the thermistor. It is not the one of the
/// microphone, which no program here may touch. USB boot has already set it up
/// (application `0x8B0354`).
fn convert(input: u32) -> u32 {
    modify(CLOCKS, 0, 1 << 3);
    modify(CONVERTER_INPUTS, 1, input);
    modify(CONVERTER_START, 0, 1 << 10);
    for _ in 0..0x1_0000 {
        if read(CONVERTER_RESULT) & CONVERTER_DONE != 0 {
            break;
        }
    }
    modify(CONVERTER_RESULT, CONVERTER_DONE, 0);
    let result = read(CONVERTER_RESULT);
    modify(CONVERTER_INPUTS, input, 1);
    modify(CLOCKS, 1 << 3, 0);
    result
}

/// As the original stage 1 does in `0x8033F4`.
pub fn battery_mv() -> u32 {
    (convert(0x142) >> 10 & 0x3FF) * 4_500 >> 10
}

/// As the original stage 1 does in `0x803450`.
pub fn thermistor_mv() -> u32 {
    (convert(0x20) & 0x3FF) * 3_300 >> 10
}
