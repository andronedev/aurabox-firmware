//! Screen test, run from RAM: the same still heart at full brightness, first
//! without (1) then with (2) the pin that seems to feed the LEDs.
#![no_std]
#![no_main]

mod board;

use board::{Leds, delay_ms, set_instruction_cache, set_main_power, spins_per_ms};
use display::{Brightness, Canvas, Rgb, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(7);

/// Read by `tools/run_ram.py`: spins per millisecond, frames per second (0: not measured).
const REPORT: *mut [u32; 2] = 0x80_FFC0 as *mut [u32; 2];

type Drawing = [&'static [u8; SIZE]; SIZE];

const ONE: Drawing = [
    b"..........", b"....##....", b"...###....", b"....##....", b"....##....",
    b"....##....", b"....##....", b"....##....", b"...####...", b"..........",
];
const TWO: Drawing = [
    b"..........", b"...####...", b"..##..##..", b"......##..", b".....##...",
    b"....##....", b"...##.....", b"..##......", b"..######..", b"..........",
];
const HEART: Drawing = [
    b"..........", b".###..###.", b"##########", b"##########", b"##########",
    b".########.", b"..######..", b"...####...", b"....##....", b"..........",
];

fn show(screen: &mut Sm1640<Leds>, drawing: Drawing, color: Rgb, seconds: u32) {
    screen.show(&Canvas::from_drawing(drawing, color).frames()[0]);
    delay_ms(seconds * 1_000);
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    set_instruction_cache(true);
    let spins = spins_per_ms();
    let mut screen = Sm1640::new(Leds::claim(spins));
    screen.show(&Canvas::from_fn(|_, _| Rgb::BLACK).frames()[0]);
    screen.on(BRIGHTNESS);

    for (digit, main_power) in [(ONE, false), (TWO, true)] {
        set_main_power(main_power);
        show(&mut screen, digit, Rgb::WHITE, 2);
        show(&mut screen, HEART, Rgb::RED, 8);
    }

    screen.off();
    set_main_power(false);
    // SAFETY: the linker script keeps these bytes out of the program.
    unsafe { REPORT.write_volatile([spins, 0]) };
    set_instruction_cache(false);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
