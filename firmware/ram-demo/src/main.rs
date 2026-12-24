//! Screen test: three scenes, each announced by its number, run from RAM.
//! It then reports its speed and returns to the boot ROM.
#![no_std]
#![no_main]

mod board;

use board::{Countdown, Leds, delay_ms, set_instruction_cache, spins_per_ms};
use display::{Brightness, Canvas, Rgb, SHADES, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(3);
const SCENE_SECONDS: u32 = 7;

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
const THREE: Drawing = [
    b"..........", b"..#####...", b"......##..", b"......##..", b"...####...",
    b"......##..", b"......##..", b"......##..", b"..#####...", b"..........",
];
const HEART: Drawing = [
    b"..........", b".###..###.", b"##########", b"##########", b"##########",
    b".########.", b"..######..", b"...####...", b"....##....", b"..........",
];

fn announce(screen: &mut Sm1640<Leds>, digit: Drawing) {
    screen.show(&Canvas::from_drawing(digit, Rgb::WHITE).frames()[0]);
    delay_ms(2_000);
}

/// Sent once: the chips do the rest.
fn still_heart(screen: &mut Sm1640<Leds>) {
    screen.show(&Canvas::from_drawing(HEART, Rgb::RED).frames()[0]);
    delay_ms(SCENE_SECONDS * 1_000);
}

/// A blue column going back and forth, one step every 60 ms.
fn moving_column(screen: &mut Sm1640<Leds>) {
    let turn = 2 * (SIZE - 1);
    for step in 0..SCENE_SECONDS as usize * 1_000 / 60 {
        let place = step % turn;
        let column = place.min(turn - place);
        screen.show(&Canvas::from_fn(|x, _| if x == column { Rgb::BLUE } else { Rgb::BLACK }).frames()[0]);
        delay_ms(60);
    }
}

/// Orange needs a shade of green, so frames follow each other without a pause.
fn shaded_heart(screen: &mut Sm1640<Leds>) -> u32 {
    let frames = Canvas::from_drawing(HEART, Rgb::new(SHADES, 1, 0)).frames();
    let mut sent = 0;
    for _ in 0..SCENE_SECONDS {
        let second = Countdown::start(1_000_000);
        while second.running() {
            for frame in &frames {
                screen.show(frame);
            }
            sent += frames.len() as u32;
        }
    }
    sent / SCENE_SECONDS
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    set_instruction_cache(true);
    let spins = spins_per_ms();
    let mut screen = Sm1640::new(Leds::claim(spins));
    screen.show(&Canvas::from_fn(|_, _| Rgb::BLACK).frames()[0]);
    screen.on(BRIGHTNESS);

    announce(&mut screen, ONE);
    still_heart(&mut screen);
    announce(&mut screen, TWO);
    moving_column(&mut screen);
    announce(&mut screen, THREE);
    let frames_per_second = shaded_heart(&mut screen);

    screen.off();
    // SAFETY: the linker script keeps these bytes out of the program.
    unsafe { REPORT.write_volatile([spins, frames_per_second]) };
    set_instruction_cache(false);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
