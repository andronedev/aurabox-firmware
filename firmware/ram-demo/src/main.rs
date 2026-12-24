//! First light: draws on the Aurabox's screen from RAM, then returns to the boot ROM.
#![no_std]
#![no_main]

mod board;

use board::{Leds, delay_us};
use display::{Brightness, Canvas, LEVELS, Rgb, SIZE, Sm1640};

const BRIGHTNESS: Brightness = Brightness::new(2);
const RED: Rgb = Rgb::new(LEVELS, 0, 0);
const GREEN: Rgb = Rgb::new(0, LEVELS, 0);
const BLUE: Rgb = Rgb::new(0, 0, LEVELS);

struct Screen {
    chips: Sm1640<Leds>,
    step: u32,
}

impl Screen {
    /// Shows `canvas` for `steps` dithering steps, `pause` microseconds apart.
    fn hold(&mut self, canvas: &Canvas, steps: u32, pause: u32) {
        for _ in 0..steps {
            self.chips.show(&canvas.render(self.step), BRIGHTNESS);
            self.step = self.step.wrapping_add(1);
            delay_us(pause);
        }
    }

    fn still(&mut self, canvas: &Canvas) {
        self.hold(canvas, 1, 1_200_000);
    }
}

/// Black to full in red, green, blue and white, from left to right.
fn shades(x: usize, y: usize) -> Rgb {
    let level = (x * usize::from(LEVELS) / (SIZE - 1)) as u8;
    match y {
        0 | 1 => Rgb::new(level, 0, 0),
        3 | 4 => Rgb::new(0, level, 0),
        6 | 7 => Rgb::new(0, 0, level),
        9 => Rgb::new(level, level, level),
        _ => Rgb::BLACK,
    }
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
extern "C" fn entry() {
    let mut screen = Screen { chips: Sm1640::new(Leds::claim()), step: 0 };

    for color in [RED, GREEN, BLUE] {
        screen.still(&Canvas::filled(color));
    }

    // Orientation: red top-left corner, green top edge, blue left edge.
    screen.still(&Canvas::from_fn(|x, y| match (x, y) {
        (0, 0) => RED,
        (_, 0) => GREEN,
        (0, _) => BLUE,
        _ => Rgb::BLACK,
    }));

    // The same shades at three refresh speeds, each announced by its number of dots.
    let shades = Canvas::from_fn(shades);
    for (index, (steps, pause)) in [(500, 5_000), (1_500, 1_000), (3_000, 100)].into_iter().enumerate() {
        screen.still(&Canvas::from_fn(|x, y| if y == 4 && x % 2 == 1 && x / 2 <= index { RED } else { Rgb::BLACK }));
        screen.hold(&shades, steps, pause);
    }

    for time in 0..400 {
        let rainbow = Canvas::from_fn(|x, y| Rgb::hue((2 * x + 2 * y) as u32 + time / 2));
        screen.hold(&rainbow, 15, 300);
    }
    screen.chips.off();
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
