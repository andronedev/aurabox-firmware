//! Screen test, run from RAM: the same orange heart, which needs a shade of
//! green, at the processor's usual speed (1) then in fast mode (2).
#![no_std]
#![no_main]

mod board;

use board::{
    Countdown, Leds, clock_register, delay_ms, pin_writes_per_ms, set_fast_mode, set_instruction_cache, set_main_power,
    spins_per_ms,
};
use display::{Brightness, Canvas, Rgb, SHADES, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(7);

/// Read by `tools/run_ram.py`: one line per speed.
const REPORT: *mut [Speed; 2] = 0x80_FFC0 as *mut [Speed; 2];

#[repr(C)]
struct Speed {
    clock_register: u32,
    spins_per_ms: u32,
    pin_writes_per_ms: u32,
    frames_per_second: u32,
}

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

fn scene(digit: Drawing) -> Speed {
    let spins_per_ms = spins_per_ms();
    let mut screen = Sm1640::new(Leds::claim(spins_per_ms));
    screen.show(&Canvas::from_fn(|_, _| Rgb::BLACK).frames()[0]);
    screen.on(BRIGHTNESS);
    still(&mut screen, digit, Rgb::WHITE, 2);
    let heart = Canvas::from_drawing(HEART, Rgb::new(SHADES, 1, 0));
    let frames_per_second = shaded(&mut screen, &heart, 8);
    screen.off();
    Speed { clock_register: clock_register(), spins_per_ms, pin_writes_per_ms: pin_writes_per_ms(), frames_per_second }
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    set_instruction_cache(true);
    set_main_power(true);
    let usual = scene(ONE);
    set_fast_mode(true);
    let fast = scene(TWO);
    set_fast_mode(false);
    set_main_power(false);
    // SAFETY: the linker script keeps these bytes out of the program.
    unsafe { REPORT.write_volatile([usual, fast]) };
    set_instruction_cache(false);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
