//! Screen test, run from RAM: every colour (1), a heart that fades in and out (2),
//! a moving rainbow (3). A picture is only sent when it changes.
#![no_std]
#![no_main]

use board::{cpu::set_instruction_cache, leds::Leds, pins::set_main_power, time::delay_ms};
use display::{Brightness, Canvas, Color, SIZE, Sm1640};

const FULL: Brightness = Brightness::new(7);
const RAINBOW: [Color; 6] = [Color::Red, Color::Yellow, Color::Green, Color::Cyan, Color::Blue, Color::Magenta];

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
    screen.show(&Canvas::from_drawing(digit, Color::White).frame());
    delay_ms(1_500);
}

/// One row per colour, from the second: the rainbow, then white.
fn palette(_: usize, y: usize) -> Color {
    match y {
        1..=6 => RAINBOW[y - 1],
        7 => Color::White,
        _ => Color::Black,
    }
}

/// The boot ROM calls it in ARM state.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
#[instruction_set(arm::a32)]
extern "C" fn entry() {
    set_instruction_cache(true);
    set_main_power(true);
    let mut screen = Sm1640::new(Leds::claim());
    screen.show(&Canvas::from_fn(|_, _| Color::Black).frame());
    screen.on(FULL);

    announce(&mut screen, ONE);
    screen.show(&Canvas::from_fn(palette).frame());
    delay_ms(5_000);

    announce(&mut screen, TWO);
    screen.show(&Canvas::from_drawing(HEART, Color::Red).frame());
    for _ in 0..4 {
        for level in (0..7).rev().chain(1..8) {
            screen.on(Brightness::new(level));
            delay_ms(90);
        }
    }

    announce(&mut screen, THREE);
    for step in 0..60 {
        screen.show(&Canvas::from_fn(|x, y| RAINBOW[(x + y + step) / 2 % RAINBOW.len()]).frame());
        delay_ms(90);
    }

    screen.off();
    set_main_power(false);
    set_instruction_cache(false);
}
