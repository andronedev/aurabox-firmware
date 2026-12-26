//! Every screen as text, for `tools/gallery.py`: a name and a duration, then rows of digits.

use display::{Canvas, Color, SIZE};
use product::clock::{Alarm, Time};
use product::control::View;
use product::menu::{Item, Menu, Values};
use product::scenes::{self, Beat, FOLDS, Scenery, Track};
use product::song::Progress;

fn print(name: &str, ms: u32, canvas: &Canvas) {
    let rows: Vec<String> =
        (0..SIZE).map(|y| (0..SIZE).map(|x| char::from(b'0' + canvas.get(x, y) as u8)).collect()).collect();
    println!("{name} {ms} {}", rows.join(" "));
}

/// Something like music: a beat, and bands that follow each their way.
fn levels(now: u32) -> [u8; SIZE] {
    let beat = f64::from(500 - now % 500) / 500.0;
    std::array::from_fn(|i| {
        let wave = (f64::from(now) / (190.0 + 37.0 * i as f64) + i as f64).sin();
        let level = (8.5 - 0.5 * i as f64) * (0.35 + 0.65 * beat.powi(1 + i as i32 / 4)) + 1.5 * wave;
        level.clamp(0.0, 10.0) as u8
    })
}

fn main() {
    let mut peaks = [0u8; SIZE];
    let mut scenery = |now: u32| {
        let levels = levels(now);
        for (peak, level) in peaks.iter_mut().zip(levels) {
            *peak = level.max(peak.saturating_sub((now % 120 == 0).into()));
        }
        Scenery {
            time: Time::new(21, 47, (now / 250 % 60) as u8),
            has_12_hours: false,
            celsius: Some(22),
            is_fahrenheit: false,
            lamp: Color::Magenta,
            levels,
            peaks,
            beat: Beat { count: now / 500, age: Some(now % 500) },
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
