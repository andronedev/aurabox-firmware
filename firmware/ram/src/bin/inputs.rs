//! Shows the inputs of the box for 40 seconds: temperature in digits, battery as a
//! green bar with a yellow dot when plugged in, and one block per button, white while
//! held and blue once seen. It only reads: nothing is switched on but the screen.
#![no_std]
#![no_main]

use board::cpu::set_instruction_cache;
use board::inputs::{battery_mv, plugged_in, pressed_buttons, thermistor_mv};
use board::leds::Leds;
use board::pins::set_main_power;
use board::time::delay_ms;
use display::{Brightness, Canvas, Color, Sm1640};
use sensors::{BUTTONS, Debounce, battery_level, celsius_tenths};

/// Where `tools/run_ram.py` looks for the results.
const REPORT: usize = 0x80_FF00;

const TICK_MS: u32 = 10;
const TICKS: u32 = 40_000 / TICK_MS;
const TICKS_PER_MEASURE: u32 = 50;
const PRESSES: usize = 40;

#[repr(C)]
struct Report {
    thermistor_mv: Range,
    battery_mv: Range,
    plugged_in: u32,
    /// The buttons that looked pressed at the very start.
    at_start: u32,
    presses: u32,
    gpios: [u8; PRESSES],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    lowest: u32,
    highest: u32,
    last: u32,
}

impl Range {
    const EMPTY: Self = Self { lowest: u32::MAX, highest: 0, last: 0 };

    fn add(&mut self, value: u32) {
        self.lowest = self.lowest.min(value);
        self.highest = self.highest.max(value);
        self.last = value;
    }
}

/// The original firmware averages 8 readings too.
fn average(read: fn() -> u32) -> u32 {
    (0..8).map(|_| read()).sum::<u32>() / 8
}

fn draw(report: &Report, held: u8, seen: u8) -> Canvas {
    let mut canvas = Canvas::from_fn(|_, _| Color::Black);
    let degrees = ((celsius_tenths(report.thermistor_mv.last) + 5) / 10).clamp(0, 99) as usize;
    canvas.draw_digit(1, 0, degrees / 10, Color::Cyan);
    canvas.draw_digit(5, 0, degrees % 10, Color::Cyan);
    canvas.set(9, 0, Color::Cyan);

    for x in 0..=battery_level(report.battery_mv.last) as usize {
        canvas.set(x, 6, Color::Green);
    }
    if report.plugged_in != 0 {
        canvas.set(9, 6, Color::Yellow);
    }

    for i in 0..BUTTONS.len() {
        let color = match (held >> i & 1, seen >> i & 1) {
            (1, _) => Color::White,
            (_, 1) => Color::Blue,
            _ => Color::Black,
        };
        for (x, y) in [(2 * i, 8), (2 * i + 1, 8), (2 * i, 9), (2 * i + 1, 9)] {
            canvas.set(x, y, color);
        }
    }
    canvas
}

/// The boot ROM calls it in ARM state.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
#[instruction_set(arm::a32)]
extern "C" fn entry() {
    set_instruction_cache(true);
    set_main_power(true);
    let mut screen = Sm1640::new(Leds::claim());
    let mut shown = Canvas::from_fn(|_, _| Color::Black);
    screen.show(&shown.frame());
    screen.on(Brightness::new(7));
    delay_ms(100);

    let mut report = Report {
        thermistor_mv: Range::EMPTY,
        battery_mv: Range::EMPTY,
        plugged_in: 0,
        at_start: pressed_buttons().into(),
        presses: 0,
        gpios: [0; PRESSES],
    };
    let (mut buttons, mut seen) = (Debounce::default(), 0);
    for tick in 0..TICKS {
        if tick % TICKS_PER_MEASURE == 0 {
            report.thermistor_mv.add(average(thermistor_mv));
            report.battery_mv.add(average(battery_mv));
            report.plugged_in = plugged_in().into();
        }
        let new = buttons.update(pressed_buttons());
        seen |= new;
        for (i, button) in BUTTONS.iter().enumerate() {
            if new >> i & 1 == 1 {
                if let Some(slot) = report.gpios.get_mut(report.presses as usize) {
                    *slot = button.gpio;
                    report.presses += 1;
                }
            }
        }
        let canvas = draw(&report, buttons.held(), seen);
        if canvas != shown {
            screen.show(&canvas.frame());
            shown = canvas;
        }
        delay_ms(TICK_MS);
    }

    screen.off();
    set_main_power(false);
    // SAFETY: the linker script keeps the program out of the report, which is large enough.
    unsafe { (REPORT as *mut Report).write_volatile(report) };
    set_instruction_cache(false);
}

const _: () = assert!(size_of::<Report>() <= 256);
