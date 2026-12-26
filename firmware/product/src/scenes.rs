//! What the screen shows, as a function of time. Eight colours and no shade: motion
//! and shapes do the work.

use display::{Canvas, Color, SIZE};

use crate::clock::{Alarm, SLEEPS, Time};
use crate::control::View;
use crate::menu::{Item, Menu, Values};
use crate::song::Progress;

/// How loud each column of the music view is, from 0 to `SIZE`.
pub type Levels = [u8; SIZE];

const RAINBOW: [Color; 6] =
    [Color::Red, Color::Yellow, Color::Green, Color::Cyan, Color::Blue, Color::Magenta];

/// One bit per dot, the left one the highest: ten times smaller than the drawing.
type Icon = [u16; SIZE];

const fn icon(lines: [&[u8; SIZE]; SIZE]) -> Icon {
    let mut icon = [0; SIZE];
    let mut i = 0;
    while i < SIZE * SIZE {
        icon[i / SIZE] = icon[i / SIZE] << 1 | (lines[i / SIZE][i % SIZE] == b'#') as u16;
        i += 1;
    }
    icon
}

fn blank() -> Canvas {
    Canvas::from_fn(|_, _| Color::Black)
}

fn draw(icon: &Icon, color: Color) -> Canvas {
    Canvas::from_fn(|x, y| if icon[y] >> (SIZE - 1 - x) & 1 == 1 { color } else { Color::Black })
}

/// The same number for the same place and moment, without a pattern to see.
fn noise(a: u32, b: u32) -> u32 {
    let mixed = (a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D);
    mixed ^ mixed >> 15
}

/// What a view needs to be drawn.
pub struct Scenery {
    pub time: Option<Time>,
    pub has_12_hours: bool,
    pub celsius: Option<i32>,
    pub is_fahrenheit: bool,
    pub lamp: Color,
    pub levels: Levels,
    /// The highest each column has been lately.
    pub peaks: Levels,
    pub beat: Beat,
    /// Of the track that plays, when the phone tells it.
    pub progress: Option<Progress>,
    /// Seconds left before the end of the countdown.
    pub countdown: u32,
}

/// The beat of the music.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beat {
    pub count: u32,
    /// Milliseconds since the last one, or nothing when the music has none.
    pub age: Option<u32>,
}

impl Beat {
    fn is_just(self, ms: u32) -> bool {
        self.age.is_some_and(|age| age < ms)
    }
}

pub fn view(view: View, scenery: &Scenery, now: u32) -> Canvas {
    match view {
        View::Clock => clock(scenery.time, scenery.has_12_hours),
        View::Temperature => temperature(scenery.celsius, scenery.is_fahrenheit),
        View::Lamp => Canvas::from_fn(|_, _| scenery.lamp),
        View::Music => music(&scenery.levels, &scenery.peaks),
        View::Forest => forest(now),
        View::Party => party(scenery.beat, now),
        View::Rainbow => rainbow(now),
        View::Countdown => clock(Some(split(scenery.countdown)), false),
        View::Pulse => pulse(&scenery.levels, scenery.beat, now),
        View::Fire => fire(&scenery.levels, scenery.beat, now),
        View::Rain => rain(now),
        View::Song => song(scenery.progress, scenery.beat),
    }
}

/// Minutes and seconds in the place of hours and minutes.
fn split(seconds: u32) -> Time {
    Time { hour: (seconds / 60).min(99) as u8, minute: (seconds % 60) as u8, second: 0 }
}

/// Two numbers, one above the other.
fn numbers(top: Option<u8>, bottom: Option<u8>, colors: [Color; 2], has_zeros: bool) -> Canvas {
    let mut canvas = blank();
    for (value, y, color) in [(top, 0, colors[0]), (bottom, 5, colors[1])] {
        let Some(value) = value else { continue };
        if value >= 10 || has_zeros || y == 5 {
            canvas.draw_digit(1, y, usize::from(value / 10), color);
        }
        canvas.draw_digit(6, y, usize::from(value % 10), color);
    }
    canvas
}

fn hour(time: Time, has_12_hours: bool) -> u8 {
    if has_12_hours { (time.hour + 11) % 12 + 1 } else { time.hour }
}

/// Hours above minutes. Between the digits a drop falls from the top to the bottom in a
/// minute.
fn clock(time: Option<Time>, has_12_hours: bool) -> Canvas {
    // Not known yet: two dashes.
    let Some(time) = time else { return draw(&DASHES, Color::Cyan) };
    let colors = [Color::White, Color::Cyan];
    let mut canvas = numbers(Some(hour(time, has_12_hours)), Some(time.minute), colors, !has_12_hours);
    let y = usize::from(time.second / 6);
    canvas.set(4, y, Color::Blue);
    canvas.set(5, y, Color::Blue);
    canvas
}

fn temperature(celsius: Option<i32>, is_fahrenheit: bool) -> Canvas {
    let Some(celsius) = celsius else { return draw(&DASHES, Color::Cyan) };
    let color = match celsius {
        ..18 => Color::Blue,
        18..25 => Color::Green,
        25..30 => Color::Yellow,
        _ => Color::Red,
    };
    let degrees = if is_fahrenheit { celsius * 9 / 5 + 32 } else { celsius };
    let value = degrees.unsigned_abs().min(199) as usize;
    let mut canvas = blank();
    if value >= 10 {
        canvas.draw_digit(1, 3, value / 10 % 10, color);
    }
    canvas.draw_digit(5, 3, value % 10, color);
    for y in 3..8 {
        if value >= 100 {
            canvas.set(0, y, Color::White);
        }
    }
    if degrees < 0 {
        canvas.set(0, 5, color);
    }
    canvas.set(9, 2, Color::White);
    canvas
}

/// Green at the bottom, red at the top, as on a mixing desk, under a white dot that
/// falls slowly.
fn music(levels: &Levels, peaks: &Levels) -> Canvas {
    Canvas::from_fn(|x, y| {
        let height = SIZE - y;
        if height == usize::from(peaks[x]) {
            return Color::White;
        }
        match height {
            _ if height > usize::from(levels[x]) => Color::Black,
            9.. => Color::Red,
            6.. => Color::Yellow,
            _ => Color::Green,
        }
    })
}

/// A diamond that swells with the bass, and a ring that leaves it on each beat. The colours
/// change every four beats, or slowly without one.
fn pulse(levels: &Levels, beat: Beat, now: u32) -> Canvas {
    const PACE: u32 = 45;
    let bass = levels[1..4].iter().map(|level| u32::from(*level)).sum::<u32>() / 3;
    let turn = if beat.age.is_some() { beat.count / 4 } else { now / 4_000 } as usize;
    let radius = bass * 2 / 3;
    let ring = beat.age.map(|age| radius + 1 + age / PACE);
    Canvas::from_fn(|x, y| match from_middle(x) + from_middle(y) {
        far if far < radius => RAINBOW[(turn + 3) % 6],
        far if far == radius => RAINBOW[(turn + 4) % 6],
        far if Some(far) == ring => Color::White,
        _ => Color::Black,
    })
}

/// How far the track is: minutes above seconds, and between them a column that fills from the
/// bottom, full at the end. Without anything to tell, a note that jumps on the beat.
fn song(progress: Option<Progress>, beat: Beat) -> Canvas {
    let Some(Progress { seconds, done }) = progress else {
        let note = draw(&NOTE, Color::Magenta);
        let drop = usize::from(!beat.is_just(120)) + 1;
        return Canvas::from_fn(|x, y| if y >= drop { note.get(x, y - drop) } else { Color::Black });
    };
    // Hours and minutes for a long mix.
    let (top, bottom) = if seconds < 6_000 { (seconds / 60, seconds % 60) } else { (seconds / 3_600, seconds / 60 % 60) };
    let mut canvas = numbers(Some(top.min(99) as u8), Some(bottom as u8), [Color::Yellow, Color::Magenta], false);
    if let Some(done) = done {
        for i in 0..2 * SIZE {
            let color = if i < done as usize { Color::Green } else { Color::Blue };
            canvas.set(4 + i % 2, SIZE - 1 - i / 2, color);
        }
    }
    canvas
}

/// From 0 for the two dots in the middle to 4 for the edges.
fn from_middle(v: usize) -> u32 {
    (2 * v as i32 - 9).unsigned_abs() / 2
}

/// Tongues that rise and fall each at their pace, with a spark now and then. Music feeds them:
/// each band its place, and all of them on a beat.
fn fire(levels: &Levels, beat: Beat, now: u32) -> Canvas {
    let step = now / 90;
    let is_silent = levels.iter().all(|level| *level == 0);
    let blast = u32::from(beat.is_just(90)) + u32::from(beat.is_just(180));
    Canvas::from_fn(|x, y| {
        let height = (SIZE - 1 - y) as u32;
        // The bass in the middle, where the fire is high.
        let level = u32::from(levels[2 * from_middle(x) as usize + x % 2]);
        let x = x as u32;
        // Between two heights drawn at random, one step in four.
        let random = |i: u32| noise(x, i) % 5 + (4 - from_middle(x as usize)) * 3 / 4;
        let phase = step + noise(x, 7) % 4;
        let tongue = (random(phase / 4) * (4 - phase % 4) + random(phase / 4 + 1) * (phase % 4)) / 4 + 1;
        let tongue = if is_silent { tongue } else { (tongue + level) / 2 + blast };
        match height {
            _ if height + 4 < tongue => Color::White,
            _ if height + 2 < tongue => Color::Yellow,
            _ if height < tongue => Color::Red,
            _ if noise(x, step.wrapping_add(height)) % 61 == 0 => Color::Yellow,
            _ => Color::Black,
        }
    })
}

/// Drops that fall each at their pace, their tail behind them.
fn rain(now: u32) -> Canvas {
    Canvas::from_fn(|x, y| {
        let pace = 70 + noise(x as u32, 1) % 90;
        let fallen = now / pace + noise(x as u32, 2) % 97;
        // One fall in three is empty.
        let head = fallen % 16;
        if noise(x as u32, fallen / 16) % 3 == 0 {
            return Color::Black;
        }
        match head.wrapping_sub(y as u32) {
            0 => Color::White,
            1 => Color::Cyan,
            2..=4 => Color::Blue,
            _ => Color::Black,
        }
    })
}

/// Three trees and a firefly.
fn forest(now: u32) -> Canvas {
    let mut canvas = draw(&FOREST, Color::Green);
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

/// Rings growing from the centre, one colour after the other: one ring for each beat, and half
/// a beat later another.
fn party(beat: Beat, now: u32) -> Canvas {
    let step = match beat.age {
        Some(age) => beat.count.wrapping_mul(2).wrapping_add((age >= 200).into()),
        None => now / 160,
    };
    Canvas::from_fn(|x, y| RAINBOW[(step.wrapping_sub(from_middle(x).max(from_middle(y))) % 6) as usize])
}

fn rainbow(now: u32) -> Canvas {
    let step = (now / 120) as usize;
    Canvas::from_fn(|x, y| RAINBOW[((x + y + step) / 2) % RAINBOW.len()])
}

// From one picture to the next.

/// The new picture pushes the old one out to the left, by `step` columns.
pub fn slide(old: &Canvas, new: &Canvas, step: usize) -> Canvas {
    Canvas::from_fn(|x, y| if x + step < SIZE { old.get(x + step, y) } else { new.get(x + step - SIZE, y) })
}

pub const FOLDS: u32 = 8;

/// The picture folds into a line, then the line into a dot: from 0, whole, to `FOLDS`, gone.
pub fn fold(picture: &Canvas, step: u32) -> Canvas {
    Canvas::from_fn(|x, y| match step {
        0..5 if from_middle(y) <= 4 - step => picture.get(x, y),
        5..FOLDS if from_middle(y) == 0 && from_middle(x) <= 2 * (FOLDS - 1 - step) => Color::White,
        _ => Color::Black,
    })
}

// What comes over the view for a moment.

/// The sign of Bluetooth, blinking slowly: the box waits for a new phone.
pub fn pairing(now: u32) -> Canvas {
    draw(&BLUETOOTH, if now % 1_000 < 600 { Color::Blue } else { Color::Cyan })
}

/// A phone that is known came back.
pub fn connected() -> Canvas {
    draw(&BLUETOOTH, Color::Green)
}

/// Something is in the 3.5 mm input.
pub fn cable() -> Canvas {
    draw(&PLUG, Color::Green)
}

/// A new phone is in.
pub fn paired() -> Canvas {
    draw(&CHECK, Color::Green)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Play,
    Pause,
    Next,
    Previous,
}

pub fn track(track: Track) -> Canvas {
    let icon = match track {
        Track::Play => &PLAY,
        Track::Pause => &PAUSE,
        Track::Next | Track::Previous => &NEXT,
    };
    let canvas = draw(icon, Color::White);
    if track == Track::Previous { Canvas::from_fn(|x, y| canvas.get(SIZE - 1 - x, y)) } else { canvas }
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

/// The bass on the left, the treble on the right.
pub fn sound(sound: u8) -> Canvas {
    let heights = if sound == 1 { [10, 9, 5, 3, 3] } else { [4, 4, 3, 3, 3] };
    Canvas::from_fn(|x, y| if y >= SIZE - heights[x / 2] { Color::Magenta } else { Color::Black })
}

/// `level` goes from 0 to 6.
pub fn battery(level: u32, is_plugged: bool) -> Canvas {
    let color = match level {
        0 => Color::Red,
        1..=2 => Color::Yellow,
        _ => Color::Green,
    };
    let mut canvas = draw(&BATTERY, Color::White);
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

/// The sky lights up from the bottom in a minute, red then yellow, and the time stays readable
/// on it.
pub fn sunrise(time: Option<Time>, has_12_hours: bool, age: u32) -> Canvas {
    let lit = (age / 3_000).min(20) as usize;
    let digits = clock(time, has_12_hours);
    Canvas::from_fn(|x, y| {
        let height = SIZE - 1 - y;
        let color = digits.get(x, y);
        match (height + 10 < lit, height < lit, color) {
            // The sky, and what is left of the night.
            (true, _, Color::Black | Color::Blue) => Color::Yellow,
            (_, true, Color::Black | Color::Blue) => Color::Red,
            (_, _, Color::Black | Color::Blue) => Color::Black,
            // The hour, then the minute.
            (true, _, Color::White) => Color::Black,
            (true, ..) => Color::Blue,
            (_, true, Color::Cyan) => Color::Yellow,
            _ => color,
        }
    })
}

/// A handset: it moves while it rings, and a red dot tells that the microphone works.
#[cfg(feature = "calls")]
pub fn call(call: bluetooth::calls::Call, age: u32, is_heard: bool) -> Canvas {
    use bluetooth::calls::Call;
    let color = match call {
        Call::Active => Color::Green,
        Call::Outgoing => Color::Cyan,
        _ => Color::White,
    };
    let handset = draw(&HANDSET, color);
    // Two short trembles, then a rest.
    let is_moving = call == Call::Incoming && age % 2_000 < 800 && age / 80 % 2 == 1;
    let mut canvas =
        if is_moving { Canvas::from_fn(|x, y| if x < 9 { handset.get(x + 1, y) } else { Color::Black }) } else { handset };
    if is_heard {
        for (x, y) in [(8, 0), (9, 0), (8, 1), (9, 1)] {
            canvas.set(x, y, Color::Red);
        }
    }
    canvas
}

// The menu.

/// `now` makes what is being changed blink.
pub fn menu(menu: &Menu, values: &Values, now: u32) -> Canvas {
    let Some(field) = menu.field else { return choice(menu.item) };
    let is_seen = now % 600 < 420;
    match menu.item {
        Item::Brightness => Canvas::from_fn(|x, y| {
            let is_step = (1..=usize::from(values.brightness)).contains(&x);
            if is_step && y + x >= 8 && y < 9 { Color::Yellow } else { Color::Black }
        }),
        Item::Sound => sound(values.sound),
        Item::Lamp => Canvas::from_fn(|_, _| values.lamp),
        Item::Sleep => sleep(values.sleep),
        Item::Alarm if field == 0 => bell(values.alarm),
        Item::Alarm => {
            let Alarm { hour, minute, .. } = values.alarm;
            let time = Time { hour, minute, second: 0 };
            fields(time, field - 1, values.has_12_hours, [Color::Yellow, Color::Green], is_seen)
        }
        Item::Clock if field == 2 => {
            let mut canvas = numbers(Some(if values.has_12_hours { 12 } else { 24 }), None, [Color::White; 2], true);
            for x in 1..9 {
                canvas.set(x, 7, Color::Blue);
            }
            canvas
        }
        Item::Clock => {
            let time = values.time.unwrap_or(Time { hour: 12, minute: 0, second: 0 });
            fields(time, field, values.has_12_hours, [Color::White, Color::Cyan], is_seen)
        }
        Item::Unit => {
            let mut canvas = draw(if values.is_fahrenheit { &FAHRENHEIT } else { &CELSIUS }, Color::Green);
            canvas.set(1, 1, Color::White);
            canvas
        }
    }
}

/// The icon of an item, and its place among the others at the bottom.
fn choice(item: Item) -> Canvas {
    let (icon, color) = match item {
        Item::Brightness => (&SUN, Color::Yellow),
        Item::Sound => (&NOTE, Color::Magenta),
        Item::Lamp => (&BULB, Color::White),
        Item::Sleep => (&MOON, Color::Cyan),
        Item::Alarm => (&BELL, Color::Yellow),
        Item::Clock => (&DIAL, Color::White),
        Item::Unit => (&THERMOMETER, Color::Red),
    };
    let mut canvas = draw(icon, color);
    for (i, each) in Item::ALL.into_iter().enumerate() {
        canvas.set(i + 1, 9, if each == item { Color::White } else { Color::Blue });
    }
    canvas
}

fn fields(time: Time, field: u8, has_12_hours: bool, colors: [Color; 2], is_seen: bool) -> Canvas {
    let shown = |of: u8, value: u8| (field != of || is_seen).then_some(value);
    let mut canvas = numbers(shown(0, hour(time, has_12_hours)), shown(1, time.minute), colors, !has_12_hours);
    // In the afternoon, for those who count to 12.
    if has_12_hours && time.hour >= 12 {
        canvas.set(9, 0, Color::Red);
    }
    canvas
}

fn bell(alarm: Alarm) -> Canvas {
    let mut canvas = draw(&BELL, if alarm.is_on { Color::Green } else { Color::Red });
    for i in 0..9 {
        if !alarm.is_on {
            canvas.set(i, i, Color::White);
        }
    }
    canvas
}

/// Minutes under a moon.
fn sleep(place: u8) -> Canvas {
    let minutes = SLEEPS[usize::from(place) % SLEEPS.len()];
    let mut canvas = numbers(None, (minutes > 0).then_some(minutes), [Color::White; 2], true);
    for (x, y) in [(4, 0), (5, 0), (3, 1), (4, 1), (3, 2), (4, 2), (7, 2), (4, 3), (5, 3), (6, 3)] {
        canvas.set(x, y, Color::Cyan);
    }
    if minutes == 0 {
        for x in 3..7 {
            canvas.set(x, 7, Color::White);
        }
    }
    canvas
}

// The drawings.

#[cfg(feature = "calls")]
const HANDSET: Icon = icon([
    b"..##......",
    b".####.....",
    b".####.....",
    b".###......",
    b".###......",
    b"..###.....",
    b"..####.##.",
    b"...######.",
    b"....#####.",
    b"......##..",
]);

const BLUETOOTH: Icon = icon([
    b"....#.....",
    b"....##....",
    b"..#.#.#...",
    b"...###....",
    b"....#.....",
    b"...###....",
    b"..#.#.#...",
    b"....##....",
    b"....#.....",
    b"..........",
]);

const PLUG: Icon = icon([
    b"....##....",
    b"....##....",
    b"..........",
    b"....##....",
    b"....##....",
    b"..######..",
    b"..######..",
    b"..######..",
    b"...####...",
    b"....##....",
]);

const CHECK: Icon = icon([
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
]);

const BATTERY: Icon = icon([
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
]);

const FOREST: Icon = icon([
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
]);

const DASHES: Icon = icon([
    b"..........",
    b"..........",
    b"...####...",
    b"..........",
    b"..........",
    b"..........",
    b"..........",
    b"...####...",
    b"..........",
    b"..........",
]);

const PLAY: Icon = icon([
    b"..........",
    b"..##......",
    b"..####....",
    b"..######..",
    b"..#######.",
    b"..#######.",
    b"..######..",
    b"..####....",
    b"..##......",
    b"..........",
]);

const PAUSE: Icon = icon([
    b"..........",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b".##....##.",
    b"..........",
]);

const NEXT: Icon = icon([
    b"..........",
    b".##...##..",
    b".###..##..",
    b".####.##..",
    b".#######..",
    b".#######..",
    b".####.##..",
    b".###..##..",
    b".##...##..",
    b"..........",
]);

const SUN: Icon = icon([
    b"....#.....",
    b".#..#..#..",
    b"..#.#.#...",
    b"...###....",
    b"####.####.",
    b"...###....",
    b"..#.#.#...",
    b".#..#..#..",
    b"..........",
    b"..........",
]);

const NOTE: Icon = icon([
    b"...#####..",
    b"...#...#..",
    b"...#...#..",
    b"...#...#..",
    b"...#...#..",
    b".###.###..",
    b".###.###..",
    b"..........",
    b"..........",
    b"..........",
]);

const BULB: Icon = icon([
    b"...####...",
    b"..######..",
    b"..######..",
    b"..######..",
    b"...####...",
    b"...####...",
    b"..........",
    b"...####...",
    b"..........",
    b"..........",
]);

const MOON: Icon = icon([
    b"...###....",
    b"..###.....",
    b".###......",
    b".###......",
    b".###....#.",
    b".####..##.",
    b"..#######.",
    b"...#####..",
    b"..........",
    b"..........",
]);

const BELL: Icon = icon([
    b"....##....",
    b"...####...",
    b"..######..",
    b"..######..",
    b"..######..",
    b".########.",
    b"..........",
    b"....##....",
    b"..........",
    b"..........",
]);

const DIAL: Icon = icon([
    b"...####...",
    b"..#....#..",
    b".#...#..#.",
    b".#...#..#.",
    b".#...##.#.",
    b".#......#.",
    b"..#....#..",
    b"...####...",
    b"..........",
    b"..........",
]);

const THERMOMETER: Icon = icon([
    b"....##....",
    b"....##....",
    b"....##....",
    b"....##....",
    b"....##....",
    b"...####...",
    b"...####...",
    b"....##....",
    b"..........",
    b"..........",
]);

const CELSIUS: Icon = icon([
    b"..........",
    b"..........",
    b"....####..",
    b"...#......",
    b"...#......",
    b"...#......",
    b"...#......",
    b"....####..",
    b"..........",
    b"..........",
]);

const FAHRENHEIT: Icon = icon([
    b"..........",
    b"..........",
    b"...#####..",
    b"...#......",
    b"...####...",
    b"...#......",
    b"...#......",
    b"...#......",
    b"..........",
    b"..........",
]);

#[cfg(test)]
mod tests {
    use super::*;

    const SCENERY: Scenery = Scenery {
        has_12_hours: true,
        is_fahrenheit: true,
        peaks: [0, 2, 3, 4, 5, 6, 7, 8, 10, 10],
        time: Some(Time { hour: 23, minute: 59, second: 0 }),
        celsius: Some(-5),
        lamp: Color::Magenta,
        levels: [0, 1, 2, 3, 4, 5, 6, 8, 9, 10],
        countdown: 7_000,
        beat: Beat { count: u32::MAX, age: Some(0) },
        progress: Some(Progress { seconds: 400_000, done: Some(20) }),
    };

    #[test]
    fn every_view_draws_at_any_time() {
        for now in [0, 499, 500, 86_400_000, u32::MAX] {
            for each in View::ALL {
                view(each, &SCENERY, now);
            }
        }
        for celsius in [-150, -1, 0, 9, 10, 99, 150] {
            temperature(Some(celsius), false);
            temperature(Some(celsius), true);
        }
    }

    #[test]
    fn the_volume_bar_is_empty_at_zero_and_full_at_the_top() {
        let lit = |canvas: Canvas| (0..SIZE).filter(|x| canvas.get(*x, 9) == Color::Cyan).count();
        assert_eq!([0, 1, 64, 127].map(|level| lit(volume(level))), [0, 1, 5, 10]);
    }

    #[test]
    fn a_picture_folds_away_and_slides_out() {
        let full = Canvas::from_fn(|_, _| Color::Green);
        let count = |canvas: Canvas| (0..100).filter(|i| canvas.get(i % 10, i / 10) != Color::Black).count();
        let counts: Vec<usize> = (0..=FOLDS).map(|step| count(fold(&full, step))).collect();
        assert_eq!(counts, [100, 80, 60, 40, 20, 20, 12, 4, 0]);
        assert_eq!([0, 3, 10].map(|step| count(slide(&full, &blank(), step))), [100, 70, 0]);
    }

    #[test]
    fn midnight_is_twelve_for_those_who_count_to_twelve() {
        let hours = [0, 1, 11, 12, 13, 23].map(|hour| super::hour(Time { hour, minute: 0, second: 0 }, true));
        assert_eq!(hours, [12, 1, 11, 12, 1, 11]);
    }
}
