//! What the screen shows, as a function of time. Eight colours and no shade: motion
//! and shapes do the work.

use display::{Canvas, Color, SIZE};

use crate::control::{Time, View};

/// How loud each column of the music view is, from 0 to `SIZE`.
pub type Levels = [u8; SIZE];

const RAINBOW: [Color; 6] =
    [Color::Red, Color::Yellow, Color::Green, Color::Cyan, Color::Blue, Color::Magenta];

fn blank() -> Canvas {
    Canvas::from_fn(|_, _| Color::Black)
}

fn drawing(lines: [&[u8; SIZE]; SIZE], color: Color) -> Canvas {
    Canvas::from_drawing(lines, color)
}

/// What a view needs to be drawn.
pub struct Scenery {
    pub time: Option<Time>,
    pub celsius: Option<i32>,
    pub lamp: Color,
    pub levels: Levels,
    /// Seconds left before the end of the countdown.
    pub countdown: u32,
}

pub fn view(view: View, scenery: &Scenery, now: u32) -> Canvas {
    match view {
        View::Clock => clock(scenery.time, now),
        View::Temperature => temperature(scenery.celsius),
        View::Lamp => Canvas::from_fn(|_, _| scenery.lamp),
        View::Music => music(&scenery.levels),
        View::Forest => forest(now),
        View::Party => party(now),
        View::Rainbow => rainbow(now),
        View::Countdown => clock(Some(split(scenery.countdown)), now),
    }
}

/// Minutes and seconds in the place of hours and minutes.
fn split(seconds: u32) -> Time {
    Time { hour: (seconds / 60).min(99) as u8, minute: (seconds % 60) as u8, second: 0 }
}

/// Hours above minutes; a dot beats once a second between them.
fn clock(time: Option<Time>, now: u32) -> Canvas {
    let mut canvas = blank();
    let Some(time) = time else {
        // The time is not known yet: two dashes.
        for (x, y) in [(3, 2), (4, 2), (5, 2), (3, 7), (4, 7), (5, 7)] {
            canvas.set(x, y, Color::Cyan);
        }
        return canvas;
    };
    for (value, y, color) in [(time.hour, 0, Color::White), (time.minute, 5, Color::Cyan)] {
        canvas.draw_digit(1, y, usize::from(value / 10), color);
        canvas.draw_digit(6, y, usize::from(value % 10), color);
    }
    if now % 1_000 < 500 {
        canvas.set(4, 4, Color::Yellow);
        canvas.set(5, 4, Color::Yellow);
    }
    canvas
}

fn temperature(celsius: Option<i32>) -> Canvas {
    let mut canvas = blank();
    let Some(celsius) = celsius else { return clock(None, 0) };
    let color = match celsius {
        ..18 => Color::Blue,
        18..25 => Color::Green,
        25..30 => Color::Yellow,
        _ => Color::Red,
    };
    let value = celsius.unsigned_abs().min(99) as usize;
    if value >= 10 {
        canvas.draw_digit(1, 2, value / 10, color);
    }
    canvas.draw_digit(5, 2, value % 10, color);
    if celsius < 0 {
        canvas.set(0, 4, color);
    }
    canvas.set(9, 1, Color::White);
    canvas
}

/// Green at the bottom, red at the top, as on a mixing desk.
fn music(levels: &Levels) -> Canvas {
    Canvas::from_fn(|x, y| {
        let height = SIZE - y;
        match height {
            _ if height > usize::from(levels[x]) => Color::Black,
            9.. => Color::Red,
            6.. => Color::Yellow,
            _ => Color::Green,
        }
    })
}

/// Three trees and a firefly.
fn forest(now: u32) -> Canvas {
    let mut canvas = drawing(
        [
            b"..........",
            b"..........",
            b"..#.......",
            b".###...#..",
            b"..#...###.",
            b".###...#..",
            b"#####.###.",
            b"..#..#####",
            b"..#....#..",
            b"##########",
        ],
        Color::Green,
    );
    canvas.set(2, 7, Color::Yellow);
    canvas.set(2, 8, Color::Yellow);
    canvas.set(7, 8, Color::Yellow);
    let step = (now / 400) as usize;
    const PATH: [(usize, usize); 8] = [(5, 1), (6, 0), (7, 1), (8, 2), (9, 1), (8, 0), (6, 1), (5, 2)];
    let (x, y) = PATH[step % PATH.len()];
    if !step.is_multiple_of(5) {
        canvas.set(x, y, Color::White);
    }
    canvas
}

/// Rings growing from the centre, one colour after the other.
fn party(now: u32) -> Canvas {
    let step = now / 160;
    Canvas::from_fn(|x, y| {
        let from_centre = |v: usize| (2 * v as i32 - 9).unsigned_abs() / 2;
        let ring = from_centre(x).max(from_centre(y));
        RAINBOW[(step.wrapping_sub(ring) % 6) as usize]
    })
}

fn rainbow(now: u32) -> Canvas {
    let step = (now / 120) as usize;
    Canvas::from_fn(|x, y| RAINBOW[((x + y + step) / 2) % RAINBOW.len()])
}

/// The sign of Bluetooth, blinking slowly: the box waits for a new phone.
pub fn pairing(now: u32) -> Canvas {
    let color = if now % 1_000 < 600 { Color::Blue } else { Color::Cyan };
    drawing(
        [
            b"....#.....",
            b"....##....",
            b"..#.#.#...",
            b"...##..#..",
            b"....#.#...",
            b"....##....",
            b"...##.#...",
            b"..#.#..#..",
            b"....#.#...",
            b"....##....",
        ],
        color,
    )
}

/// A new phone is in.
pub fn paired() -> Canvas {
    drawing(
        [
            b"..........",
            b"..........",
            b".........#",
            b"........##",
            b".......##.",
            b"#.....##..",
            b"##...##...",
            b".##.##....",
            b"..###.....",
            b"...#......",
        ],
        Color::Green,
    )
}

/// A bar of ten steps that fills from the left.
pub fn volume(volume: u8) -> Canvas {
    let lit = usize::from(volume).div_ceil(13);
    Canvas::from_fn(|x, y| match (x < lit, y >= 9 - x * 8 / 9) {
        (true, true) => Color::Cyan,
        (false, true) if y == 9 => Color::Blue,
        _ => Color::Black,
    })
}

/// The number of the sound: 3, then 6 and 7. The others were tried and are gone.
pub fn sound(sound: u8) -> Canvas {
    let mut canvas = Canvas::from_fn(|_, _| Color::Black);
    canvas.draw_digit(3, 2, [3, 6, 7][usize::from(sound.min(2))], Color::Magenta);
    canvas
}

/// `level` goes from 0 to 6.
pub fn battery(level: u32, is_plugged: bool) -> Canvas {
    let color = match level {
        0 => Color::Red,
        1..=2 => Color::Yellow,
        _ => Color::Green,
    };
    let mut canvas = drawing(
        [
            b"...####...",
            b".########.",
            b".#......#.",
            b".#......#.",
            b".#......#.",
            b".#......#.",
            b".#......#.",
            b".#......#.",
            b".########.",
            b"..........",
        ],
        Color::White,
    );
    for y in 0..level.min(6) as usize {
        for x in 2..8 {
            canvas.set(x, 7 - y, color);
        }
    }
    if is_plugged {
        for (x, y) in [(5, 2), (4, 3), (3, 4), (4, 4), (5, 4), (6, 4), (5, 5), (4, 6)] {
            canvas.set(x, y, Color::White);
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENERY: Scenery = Scenery {
        time: Some(Time { hour: 23, minute: 59, second: 0 }),
        celsius: Some(-5),
        lamp: Color::Magenta,
        levels: [0, 1, 2, 3, 4, 5, 6, 8, 9, 10],
        countdown: 7_000,
    };

    #[test]
    fn every_view_draws_at_any_time() {
        for now in [0, 499, 500, 86_400_000, u32::MAX] {
            for each in View::ALL {
                view(each, &SCENERY, now);
            }
        }
        for celsius in [-150, -1, 0, 9, 10, 99, 150] {
            temperature(Some(celsius));
        }
    }

    #[test]
    fn the_volume_bar_is_empty_at_zero_and_full_at_the_top() {
        let lit = |canvas: Canvas| (0..SIZE).filter(|x| canvas.get(*x, 9) == Color::Cyan).count();
        assert_eq!([0, 1, 64, 127].map(|level| lit(volume(level))), [0, 1, 5, 10]);
    }
}
