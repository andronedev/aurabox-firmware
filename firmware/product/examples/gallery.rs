//! Every screen as text, for `tools/gallery.py`: a name and a duration, then rows of digits.

use display::{Canvas, Color, SIZE};
use product::clock::{Alarm, Time};
use product::control::View;
use product::hearing::Hearing;
use product::menu::{Item, Menu, Values};
use product::scenes::{self, Beat, FOLDS, Levels, Scenery, Track};
use product::song::Progress;

fn print(name: &str, ms: u32, canvas: &Canvas) {
    let rows: Vec<String> =
        (0..SIZE).map(|y| (0..SIZE).map(|x| char::from(b'0' + canvas.get(x, y) as u8)).collect()).collect();
    println!("{name} {ms} {}", rows.join(" "));
}

const PICTURE_MS: u32 = 40;
/// What the box needs to know the song: its usual level and its beat.
const LISTENED: u32 = 16_000;

/// What the box hears of a small tune at 120 per minute: kick, clap, hat, bass and a few notes.
fn hear_tune(ms: u32) -> Vec<(Levels, Levels, Beat)> {
    const RATE: f64 = 44_100.0;
    const BASS: [f64; 4] = [55.0, 55.0, 65.4, 49.0];
    const NOTES: [f64; 8] = [440.0, 659.3, 880.0, 1_318.5, 1_046.5, 784.0, 987.8, 587.3];
    let (mut analyser, mut hearing) = (player::Analyser::new(), Hearing::new());
    let (mut noise, mut peaks, mut count, mut last) = (1u32, [0u8; SIZE], 0, None);
    let mut picture = |i: u32| {
        let samples: [i16; 1_764] = std::array::from_fn(|k| {
            let at = f64::from(i) * 0.04 + k as f64 / RATE;
            let (beat, half, quarter) = (at % 0.5, at % 0.25, at % 0.125);
            let (beats, sixteenths) = ((at / 0.5) as usize, (at / 0.125) as usize);
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = f64::from(noise >> 16) / 32_768.0 - 1.0;
            let wave = |hertz: f64| (std::f64::consts::TAU * hertz * at).sin();
            let kick = (std::f64::consts::TAU * (48.0 * beat - 5.0 * (-beat * 30.0).exp())).sin() * (-beat * 9.0).exp();
            let clap = if beats % 2 == 1 { hiss * (-beat * 22.0).exp() } else { 0.0 };
            let hat = if (at / 0.25) as usize % 2 == 1 { hiss * (-half * 40.0).exp() } else { 0.0 };
            let low = BASS[beats / 4 % 4];
            let bass = (wave(low) + 0.5 * wave(2.0 * low) + 0.3 * wave(3.0 * low)) * (beat * 4.0).min(1.0);
            let note = NOTES[(sixteenths * 5 + beats / 8) % 8];
            let lead = (wave(note) + 0.4 * wave(2.0 * note) + 0.2 * wave(4.0 * note)) * (-quarter * 14.0).exp();
            // It breathes over eight beats.
            let swell = 0.55 + 0.45 * (std::f64::consts::TAU * at / 4.0).sin();
            ((0.42 * kick + 0.14 * clap + 0.1 * hat + 0.12 * bass + 0.13 * lead * swell) * 26_000.0) as i16
        });
        analyser.run(&samples);
        let (levels, has_beat) = hearing.hear(&analyser.loudness());
        for (peak, level) in peaks.iter_mut().zip(levels) {
            *peak = level.max(peak.saturating_sub((i % 3 == 0).into()));
        }
        let now = i * PICTURE_MS;
        if has_beat {
            (count, last) = (count + 1, Some(now));
        }
        (levels, peaks, Beat { count, age: last.map(|last| now - last).filter(|age| *age < 1_500) })
    };
    (0..(LISTENED + ms) / PICTURE_MS).map(&mut picture).skip((LISTENED / PICTURE_MS) as usize).collect()
}

/// The box as one goes through it, for the first image of the README.
#[cfg(not(feature = "calls"))]
fn hero(scenery: &dyn Fn(u32) -> Scenery) {
    let values = Values {
        brightness: 5,
        sound: 1,
        lamp: Color::Cyan,
        sleep: 3,
        alarm: Alarm { is_on: true, hour: 7, minute: 30, scene: 0 },
        time: Time::new(21, 47, 0),
        has_12_hours: false,
        is_fahrenheit: false,
    };
    let mut song = product::song::Song::new();
    let view = |view| move |now: u32, _: u32| scenes::view(view, &scenery(now), now);
    let mut names = |now: u32, age: u32| {
        if age == 0 {
            song.set_names(b"Hello", b"World", now);
        }
        song.names(false, now).unwrap_or_else(|| scenes::view(View::Song, &scenery(now), now))
    };
    let menu = |now: u32, age: u32| {
        let mut menu = Menu::new(now);
        menu.item = Item::ALL[(age / 450) as usize % Item::ALL.len()];
        scenes::menu(&menu, &values, now)
    };
    let sunrise = |_: u32, age: u32| scenes::sunrise(Time::new(7, 30, 0), false, age * 26);
    let parts: [(&str, u32, &mut dyn FnMut(u32, u32) -> Canvas); 8] = [
        ("music", 3_000, &mut view(View::Music)),
        ("pulse", 3_000, &mut view(View::Pulse)),
        ("fire", 2_520, &mut view(View::Fire)),
        ("song", 5_600, &mut names),
        ("party", 2_000, &mut view(View::Party)),
        ("clock", 1_520, &mut view(View::Clock)),
        ("menu", 3_160, &mut { menu }),
        ("alarm", 2_800, &mut { sunrise }),
    ];
    let (mut now, mut last) = (0, None);
    for (name, length, draw) in parts {
        for age in (0..length).step_by(PICTURE_MS as usize) {
            let picture = draw(now, age);
            let step = (age / PICTURE_MS * 2 + 2) as usize;
            let shown = match &last {
                Some(last) if step < SIZE => scenes::slide(last, &picture, step),
                _ => picture.clone(),
            };
            print(&format!("hero-{name}"), PICTURE_MS, &shown);
            now += PICTURE_MS;
            if age + PICTURE_MS >= length {
                last = Some(picture);
            }
        }
    }
}

fn main() {
    let tune = hear_tune(30_000);
    let scenery = |now: u32| {
        let (levels, peaks, beat) = tune[(now / PICTURE_MS) as usize];
        Scenery {
            time: Time::new(21, 47, (now / 250 % 60) as u8),
            has_12_hours: false,
            celsius: Some(22),
            is_fahrenheit: false,
            lamp: Color::Magenta,
            levels,
            peaks,
            beat,
            progress: Some(Progress { seconds: 83 + now / 1_000, done: Some(8) }),
            countdown: 0,
        }
    };
    let names = ["clock", "temperature", "lamp", "music", "forest", "party", "rainbow", "", "pulse", "fire", "rain", "song"];
    for (view, name) in View::ALL.into_iter().zip(names) {
        for now in (0..4_000).step_by(40).filter(|_| !name.is_empty()) {
            print(name, 40, &scenes::view(view, &scenery(now), now));
        }
    }
    #[cfg(not(feature = "calls"))]
    {
        hero(&scenery);
        let mut song = product::song::Song::new();
        song.set_names(b"Porto", b"Worakls", 0);
        song.set_position(Some(330_000), Some(200_000), true, 0);
        for now in (0..8_000).step_by(80) {
            let Some(picture) = song.names(false, now) else { break };
            print("names", 80, &picture);
        }
    }
    let values = Values {
        brightness: 5,
        sound: 1,
        lamp: Color::Cyan,
        sleep: 3,
        alarm: Alarm { is_on: true, hour: 7, minute: 30, scene: 0 },
        time: Time::new(21, 47, 0),
        has_12_hours: false,
        is_fahrenheit: false,
    };
    let items = ["brightness", "sound", "lamp", "sleep", "alarm", "clock", "unit"];
    for (item, name) in Item::ALL.into_iter().zip(items) {
        let mut menu = Menu::new(0);
        menu.item = item;
        print(&format!("menu-{name}"), 1_000, &scenes::menu(&menu, &values, 0));
        for field in 0..if matches!(item, Item::Alarm | Item::Clock) { 3 } else { 1 } {
            menu.field = Some(field);
            print(&format!("set-{name}-{field}"), 1_000, &scenes::menu(&menu, &values, 0));
        }
    }
    print("alarm-off", 1_000, &{
        let mut menu = Menu::new(0);
        (menu.item, menu.field) = (Item::Alarm, Some(0));
        scenes::menu(&menu, &Values { alarm: Alarm::default(), ..values }, 0)
    });
    print("volume", 1_000, &scenes::volume(80));
    print("battery", 1_000, &scenes::battery(4, true));
    print("bass-boost", 1_000, &scenes::sound(1));
    #[cfg(feature = "calls")]
    {
        use bluetooth::calls::Call;
        print("call-in", 1_000, &scenes::call(Call::Incoming, 0, false));
        print("in-call", 1_000, &scenes::call(Call::Active, 0, true));
        print("call-muted", 1_000, &scenes::call(Call::Active, 0, false));
    }
    print("pairing", 1_000, &scenes::pairing(0));
    print("paired", 1_000, &scenes::paired());
    print("cable", 1_000, &scenes::cable());
    for (name, track) in
        [("play", Track::Play), ("pause", Track::Pause), ("next", Track::Next), ("previous", Track::Previous)]
    {
        print(name, 1_000, &scenes::track(track));
    }
    for age in (0..75_000).step_by(1_500) {
        print("sunrise", 80, &scenes::sunrise(Time::new(7, 0, 0), false, age));
    }
    let clock = scenes::view(View::Clock, &scenery(0), 0);
    for step in 0..=FOLDS {
        print("standby", 60, &scenes::fold(&clock, step));
    }
    let fire = scenes::view(View::Fire, &scenery(400), 400);
    for step in (0..=SIZE).step_by(2) {
        print("change", 60, &scenes::slide(&clock, &fire, step));
    }
}
