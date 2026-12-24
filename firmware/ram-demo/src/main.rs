//! Screen test, run from RAM: a still red heart (1), then the same heart in
//! orange, which needs a shade of green (2).
#![no_std]
#![no_main]

mod board;

use board::{Countdown, Leds, delay_ms, set_instruction_cache, set_main_power, spins_per_ms};
use display::{Brightness, Canvas, Rgb, SHADES, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(7);

/// Read by `tools/run_ram.py`: spins per millisecond, frames per second.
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

/// A pure colour is sent once: the chips do the rest.
fn still(screen: &mut Sm1640<Leds>, drawing: Drawing, color: Rgb, seconds: u32) {
    screen.show(&Canvas::from_drawing(drawing, color).frames()[0]);
    delay_ms(seconds * 1_000);
}

/// A shade needs frames that follow each other without a pause.
fn shaded(screen: &mut Sm1640<Leds>, canvas: &Canvas, seconds: u32) -> u32 {
    let frames = canvas.frames();
    let mut sent = 0;
    for _ in 0..seconds {
        let second = Countdown::start(1_000_000);
        while second.running() {
            for frame in &frames {
                screen.show(frame);
            }
            sent += frames.len() as u32;
        }
    }
    sent / seconds
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    set_instruction_cache(true);
    let spins = spins_per_ms();
    set_main_power(true);
    let mut screen = Sm1640::new(Leds::claim(spins));
    screen.show(&Canvas::from_fn(|_, _| Rgb::BLACK).frames()[0]);
    screen.on(BRIGHTNESS);

    still(&mut screen, ONE, Rgb::WHITE, 2);
    still(&mut screen, HEART, Rgb::RED, 6);
    still(&mut screen, TWO, Rgb::WHITE, 2);
    let heart = Canvas::from_drawing(HEART, Rgb::new(SHADES, 1, 0));
    let frames_per_second = shaded(&mut screen, &heart, 8);

    screen.off();
    set_main_power(false);
    // SAFETY: the linker script keeps these bytes out of the program.
    unsafe { REPORT.write_volatile([spins, frames_per_second]) };
    set_instruction_cache(false);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
