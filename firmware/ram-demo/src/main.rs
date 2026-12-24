//! Screen test, run from RAM, with the original application's clock: an orange
//! heart, redrawn whole (1), then three orange bars, where a single grid of each
//! chip changes, much faster (2). If only the bars are steady, speed is missing;
//! if they flicker too, the chips cannot show shades this way.
#![no_std]
#![no_main]

mod board;

use board::{
    Countdown, Leds, application_clock, clock_register, delay_ms, pin_writes_per_ms, set_clock, set_instruction_cache,
    set_main_power, spins_per_ms,
};
use display::{Brightness, CHIPS, Canvas, Rgb, SHADES, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(7);

/// Read by `tools/run_ram.py`: the speeds reached.
const REPORT: *mut Speeds = 0x80_FFC0 as *mut Speeds;

#[repr(C)]
struct Speeds {
    clock_register: u32,
    spins_per_ms: u32,
    pin_writes_per_ms: u32,
    frames_per_second: u32,
    grids_per_second: u32,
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

/// How many times `send` runs in a second, with no pause in between.
fn repeat(seconds: u32, mut send: impl FnMut()) -> u32 {
    let mut sent = 0;
    for _ in 0..seconds {
        let second = Countdown::start(1_000_000);
        while second.running() {
            send();
            sent += 1;
        }
    }
    sent / seconds
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    set_instruction_cache(true);
    set_main_power(true);
    let usb_boot_clock = clock_register();
    set_clock(application_clock(usb_boot_clock));
    let (spins_per_ms, pin_writes_per_ms) = (spins_per_ms(), pin_writes_per_ms());

    let mut screen = Sm1640::new(Leds::claim(spins_per_ms, pin_writes_per_ms));
    screen.show(&Canvas::from_fn(|_, _| Rgb::BLACK).frames()[0]);
    screen.on(BRIGHTNESS);

    still(&mut screen, ONE, Rgb::WHITE, 2);
    let heart = Canvas::from_drawing(HEART, Rgb::new(SHADES, 1, 0)).frames();
    let hearts = repeat(8, || heart.iter().for_each(|frame| screen.show(frame)));

    still(&mut screen, TWO, Rgb::WHITE, 2);
    // Grid 0 is the red of these pixels, grid 1 their green.
    let bars = Canvas::from_fn(|x, y| if y % 4 == 0 && x > 1 { Rgb::RED } else { Rgb::BLACK });
    screen.show(&bars.frames()[0]);
    let greens = repeat(8, || [0xFF, 0, 0].into_iter().for_each(|green| screen.show_grid(1, [green; CHIPS])));

    screen.off();
    let speeds = Speeds {
        clock_register: clock_register(),
        spins_per_ms,
        pin_writes_per_ms,
        frames_per_second: hearts * heart.len() as u32,
        grids_per_second: greens * 3,
    };
    set_clock(usb_boot_clock);
    set_main_power(false);
    // SAFETY: the linker script keeps these bytes out of the program.
    unsafe { REPORT.write_volatile(speeds) };
    set_instruction_cache(false);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
