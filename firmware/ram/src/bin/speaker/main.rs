//! The whole firmware, run from RAM: nothing is written to the flash, and switching
//! the box off brings the original back. Holding minus and plus for three seconds
//! ends it, and gives the box back to `tools/run_ram.py`.
#![no_std]
#![no_main]

#[cfg(feature = "calls")]
mod calls;
mod cell;
mod input;
mod log;
mod output;
mod saved;

use core::arch::global_asm;

use bluetooth::avdtp::{self, Format};
use bluetooth::host::{LINKS, Notice};
use bluetooth::{Address, App, Event, Host, LinkId, LinkKey, Settings};
use board::cpu::{self, Interrupts};
use board::leds::Leds;
use board::radio::{self, Radio};
use board::rescue::{self, Crash};
use board::time::{self, Stopwatch};
use board::{clock, inputs, pins, power, sound};
use display::{Brightness, Canvas, Color, Sm1640};
use player::Player;
use product::clock::{Date, Time};
use product::{Action, Power, Product};
use sensors::celsius_tenths;

use cell::Global;
use log::{Note, note};
use output::Output;
use saved::Keeper;

const BUTTON_PERIOD: u32 = 10;
const PICTURE_PERIOD: u32 = 40;
const MEASURE_PERIOD: u32 = 1_000;
const COUNTERS_PERIOD: u32 = 30_000;
/// Minus and plus, in the order of `sensors::BUTTONS`.
const END_BUTTONS: u8 = 0b01100;
const END_TIME: u32 = 3_000;
const RADIO_STARTS: u32 = 3;
/// After this the crashes before it are forgotten.
const HEALTHY_TIME: u32 = 600_000;

/// What comes after the program, once it is installed.
#[derive(Clone, Copy)]
enum End {
    Restart,
    Off,
}

/// The box as the Bluetooth stack sees it.
struct Speaker {
    product: Product,
    player: Player,
    formats: [Option<Format>; LINKS],
    heard: Option<LinkId>,
    /// The stream heard has just changed.
    started: Option<Format>,
    is_lost: bool,
    input: input::Input,
    #[cfg(feature = "calls")]
    voice: calls::Voice,
}

impl App for Speaker {
    fn key(&mut self, address: Address) -> Option<LinkKey> {
        self.product.key(address)
    }

    fn event(&mut self, link: LinkId, event: Event<'_>) {
        let i = usize::from(link.0);
        match event {
            Event::Media(media) => {
                if self.heard == Some(link) {
                    self.player.receive(&media);
                }
                return;
            }
            Event::StreamConfigured(format) => {
                self.formats[i] = Some(format);
                note(Note::StreamConfigured, u32::from(format.codec as u8) << 24 | format.sample_rate);
            }
            #[cfg(feature = "calls")]
            Event::Voice(bytes) => {
                self.voice.heard(bytes);
                self.player.receive_raw(bytes);
                return;
            }
            #[cfg(feature = "calls")]
            Event::Call(call) => note(Note::Call, call as u32),
            #[cfg(feature = "calls")]
            Event::VoiceStarted => note(Note::Voice, 1),
            #[cfg(feature = "calls")]
            Event::VoiceStopped => note(Note::Voice, 0),
            Event::Connected(_) => note(Note::Connected, link.0.into()),
            Event::Disconnected(_) => note(Note::Disconnected, link.0.into()),
            Event::Secured => note(Note::Secured, link.0.into()),
            Event::Paired { .. } => note(Note::Paired, link.0.into()),
            Event::StreamStarted => note(Note::StreamStarted, link.0.into()),
            Event::StreamSuspended | Event::StreamClosed => note(Note::StreamStopped, link.0.into()),
            Event::Volume(volume) => note(Note::VolumeFromPhone, volume.into()),
            Event::SerialOpened => note(Note::SerialOpened, link.0.into()),
            Event::HomeOpened => note(Note::HomeOpened, link.0.into()),
            _ => {}
        }
        self.product.event(link, event);
        self.follow();
    }

    fn notice(&mut self, notice: Notice) {
        match notice {
            Notice::Ready { version, .. } => note(Note::HostReady, version.into()),
            Notice::Unreachable(_) => note(Note::HostUnreachable, 0),
            Notice::Lost => {
                note(Note::HostLost, 0);
                self.is_lost = true;
            }
        }
        self.product.notice(notice);
        self.follow();
    }
}

impl Speaker {
    /// Plays the link that the product has chosen.
    fn follow(&mut self) {
        if !self.product.is_input_heard() {
            self.input.close(&mut self.player);
        }
        #[cfg(feature = "calls")]
        if self.voice.follow(self.product.has_voice(), &mut self.player) {
            // Once the call is over, the music starts again as if it was new.
            self.heard = None;
            return;
        }
        let source = self.product.source();
        if source == self.heard {
            return;
        }
        self.heard = source;
        self.player.stop();
        if let Some(format) = source.and_then(|link| self.formats[usize::from(link.0)]) {
            self.player.start(format, output::rate_for(format).hertz());
            self.started = Some(format);
        }
    }
}

static HOST: Global<Host> = Global::new(Host::new(Settings {
    name: "AuraBox",
    endpoints: &[avdtp::AAC, avdtp::SBC],
    delay: player::DELAY,
}));
static SPEAKER: Global<Speaker> = Global::new(Speaker {
    product: Product::new(),
    player: Player::new(),
    formats: [None; LINKS],
    heard: None,
    started: None,
    is_lost: false,
    input: input::Input::new(),
    #[cfg(feature = "calls")]
    voice: calls::Voice::new(),
});
/// Apart: the rest of the memory is full. With phone calls, code takes that place.
#[cfg_attr(not(feature = "calls"), unsafe(link_section = ".zeroed"))]
#[cfg_attr(feature = "calls", unsafe(link_section = ".late"))]
static RADIO: Global<Radio> = Global::new(Radio::new());

struct Screen {
    lines: Sm1640<Leds>,
    shown: Option<(Canvas, u8)>,
}

// Pictures take hundreds of bytes: the functions that make them are not inlined into the
// main loop, which stays on the stack under everything else.
impl Screen {
    #[inline(never)]
    fn show(&mut self, picture: Option<(Canvas, u8)>) {
        if picture == self.shown {
            return;
        }
        match &picture {
            Some((canvas, brightness)) => {
                if self.shown.as_ref().is_none_or(|(shown, _)| shown != canvas) {
                    self.lines.show(&canvas.frame());
                }
                if self.shown.as_ref().is_none_or(|(_, shown)| shown != brightness) {
                    self.lines.on(Brightness::new(*brightness));
                }
            }
            None => self.lines.off(),
        }
        self.shown = picture;
    }

    /// A number for what went wrong.
    #[cfg_attr(feature = "calls", unsafe(link_section = ".low"))]
    #[inline(never)]
    fn show_number(&mut self, number: usize) {
        let mut canvas = Canvas::from_fn(|_, _| Color::Black);
        canvas.draw_digit(3, 2, number, Color::Red);
        self.show(Some((canvas, 7)));
    }

    fn show_fault(&mut self, number: usize) {
        self.show_number(number);
        time::wait_ms(3_000);
    }

    /// Dots while the radio starts.
    #[cfg_attr(feature = "calls", unsafe(link_section = ".low"))]
    #[inline(never)]
    fn show_start(&mut self) {
        self.show(Some((Canvas::from_fn(|x, y| if y == 4 && x % 3 == 1 { Color::Blue } else { Color::Black }), 7)));
    }
}

#[inline(never)]
fn draw(speaker: &mut Speaker, screen: &mut Screen) {
    let has_music = speaker.heard.is_some() || speaker.input.is_open();
    let loudness = has_music.then(|| speaker.player.loudness());
    screen.show(speaker.product.picture(loudness.as_ref()));
}

fn is_due(now: u32, due: &mut u32, period: u32) -> bool {
    let is_due = now.wrapping_sub(*due) < u32::MAX / 2;
    if is_due {
        *due = now.wrapping_add(period);
    }
    is_due
}

/// Tries twice, then shows what went wrong.
#[unsafe(link_section = ".low")]
#[inline(never)]
fn start_radio(
    radio: &mut Radio,
    host: &mut Host,
    screen: &mut Screen,
    output: &mut Output,
    player: &mut Player,
) -> bool {
    for is_last in [false, true] {
        let mut seen = radio::Start::default();
        let result = radio.start(&mut seen, &mut || output.fill(player));
        note_start(radio, &seen);
        let Err(fault) = result else {
            note(Note::RadioStarted, seen.milliseconds);
            host.start(time::now());
            return true;
        };
        note(Note::RadioFault, fault as u32);
        if is_last {
            screen.show_number(1 + fault as usize);
            time::wait_until(3_000, || {
                output.fill(player);
                false
            });
        }
    }
    false
}

fn note_start(radio: &Radio, seen: &radio::Start) {
    for word in seen.version.chunks(4) {
        note(Note::RadioVersion, word.iter().fold(0, |sum, byte| sum << 8 | u32::from(*byte)));
    }
    note(Note::RadioSpeed, seen.speed_answered.into());
    note(Note::FlashTries, seen.flash.count);
    if seen.flash.count != 1 {
        note(Note::FlashWrong, seen.flash.wrong);
    }
    note(Note::RadioPatch, seen.pieces.into());
    if let Some((piece, status)) = seen.refused {
        note(Note::RadioRefused, u32::from(piece) << 8 | u32::from(status));
    }
    for value in radio.port() {
        note(Note::RadioPort, value);
    }
}

/// Writes the counters that have changed since `last`.
#[inline(never)]
#[cfg_attr(not(feature = "calls"), unsafe(link_section = ".low"))]
fn write_counters(speaker: &Speaker, output: &Output, radio: &Radio, idle: u32, last: &mut [u32; 12]) {
    let counters = speaker.player.counters();
    let (_, blocks) = output.counters();
    let (lost, skipped) = radio.faults();
    let now = [
        (Note::Battery, inputs::battery_mv()),
        (Note::Temperature, inputs::thermistor_mv()),
        (Note::Plugged, inputs::plugged_in().into()),
        (Note::Idle, idle),
        (Note::Packets, counters.packets),
        (Note::Missing, counters.missing),
        (Note::Damaged, counters.damaged),
        (Note::Gaps, counters.gaps),
        (Note::BlocksMissing, blocks),
        (Note::BytesLost, lost),
        (Note::BytesSkipped, skipped),
        (Note::RadioStorms, cpu::storms()),
    ];
    for ((name, value), last) in now.into_iter().zip(last) {
        if value != *last {
            *last = value;
            note(name, value);
        }
    }
}

/// Keeps the day when only the time is told.
fn set_clock(time: Time, date: Option<Date>) {
    let Time { hour, minute, second } = time;
    let known = clock::now().map(|now| Date { year: now.year, month: now.month, day: now.day, weekday: now.weekday });
    let Date { year, month, day, weekday } =
        date.or(known).unwrap_or(Date { year: 26, month: 1, day: 1, weekday: 4 });
    clock::set_now(&clock::Moment { year, month, day, weekday, hour, minute, second });
}

/// The box starts a minute before its alarm, to be ready when it rings.
fn leave_alarm(product: &Product) {
    let Some(alarm) = product.alarm() else { return clock::clear_alarm() };
    let minutes = (u32::from(alarm.hour) * 60 + u32::from(alarm.minute) + 1_439) % 1_440;
    if let Some(now) = clock::now() {
        clock::set_alarm(&now.next((minutes / 60) as u8, (minutes % 60) as u8));
    }
}

#[inline(never)]
#[cfg_attr(feature = "calls", unsafe(link_section = ".low"))]
fn act(host: &mut Host, speaker: &mut Speaker, keeper: &mut Keeper) -> bool {
    let Some(action) = speaker.product.next_action() else { return false };
    match action {
        Action::OpenTo { known, new } => host.open_to(known, new),
        Action::Connect(address) => {
            if !host.connect(address) {
                speaker.product.notice(Notice::Unreachable(address));
            }
        }
        Action::Disconnect(link) => host.disconnect(link),
        Action::Press(link, button) => host.press(link, button),
        Action::AskTrack(link) => host.ask_track(link),
        Action::TellVolume(link, volume) => host.set_volume(link, volume),
        Action::SendSerial(link, message) => _ = host.send_serial(link, message.framed().as_bytes()),
        Action::SendHome(link, message) => _ = host.send_home(link, message.as_bytes()),
        Action::Tune(place, values) => speaker.player.tune(place, values),
        #[cfg(feature = "calls")]
        Action::Call(link, request) => _ = host.ask(link, request),
        Action::Save => keeper.phones_changed(),
        Action::SetClock(time, date) => set_clock(time, date),
    }
    true
}

fn run(host: &mut Host, speaker: &mut Speaker, radio: &mut Radio, screen: &mut Screen) -> End {
    let mut output = Output::new();
    let mut keeper = Keeper::load(&mut speaker.product);
    clock::clear_alarm();
    if let Some(now) = clock::now()
        && let Some(time) = Time::new(now.hour, now.minute, now.second)
    {
        speaker.product.set_time(time);
    }
    screen.show_start();
    output.open();
    if output.is_broken() {
        screen.show_fault(4);
    }
    let mut starts = 1;
    let mut has_radio = start_radio(radio, host, screen, &mut output, &mut speaker.player);

    let now = time::now();
    let (mut buttons_due, mut picture_due, mut measure_due, mut counters_due) = (now, now, now, now);
    let (mut last_held, mut end_since) = (0, None);
    let mut state = Power::On;
    let (mut idle, mut written) = (0, [0; 12]);
    let mut end = End::Restart;
    loop {
        rescue::alive();
        let now = time::now();
        let mut is_busy = false;
        while radio.receive(|kind, packet| host.receive(kind, packet, &mut *speaker)) {
            is_busy = true;
        }
        if has_radio {
            host.tick(now, speaker);
        }
        speaker.product.tick(now);

        if is_due(now, &mut buttons_due, BUTTON_PERIOD) {
            let held = inputs::pressed_buttons();
            if held != last_held {
                last_held = held;
                note(Note::Button, held.into());
            }
            let is_ending = held & END_BUTTONS == END_BUTTONS;
            speaker.product.buttons(held);
            speaker.product.cable(inputs::has_cable());
            let since = is_ending.then(|| end_since.unwrap_or(now));
            if since.is_some_and(|since| now.wrapping_sub(since) > END_TIME) {
                break;
            }
            end_since = since;
        }
        if is_due(now, &mut measure_due, MEASURE_PERIOD) {
            let celsius = (celsius_tenths(inputs::thermistor_mv()) + 5) / 10;
            speaker.product.sensors(celsius, inputs::battery_mv(), inputs::plugged_in());
            keeper.tick(now, &speaker.product, speaker.player.is_stopped());
            if power::is_installed() {
                if speaker.product.is_worn_out() {
                    end = End::Off;
                    break;
                }
                if now > HEALTHY_TIME {
                    power::forget_crashes();
                }
            }
        }
        while act(host, speaker, &mut keeper) {}
        speaker.follow();

        if speaker.product.power() != state && !speaker.product.is_closing() {
            state = speaker.product.power();
            note(Note::Power, (state == Power::On).into());
            match state {
                Power::On => output.open(),
                Power::Standby => output.close(),
            }
        }
        #[cfg(feature = "calls")]
        if speaker.product.has_voice() {
            output.set_rate(calls::RATE);
        }
        if let Some(format) = speaker.started.take() {
            output.set_rate(output::rate_for(format));
        }
        if speaker.product.is_input_heard() && output.is_open() {
            speaker.input.play(&mut output, &mut speaker.player);
        }
        speaker.player.set_volume(speaker.product.heard_volume());
        output.set_ring(speaker.product.ring());
        speaker.player.set_sound(speaker.product.sound());
        output.fill(&mut speaker.player);

        while has_radio && radio.can_send() && host.transmit(|byte| radio.send_byte(byte)) {
            is_busy = true;
        }
        #[cfg(feature = "calls")]
        if let Some(handle) = host.voice() {
            speaker.voice.speak(handle, speaker.product.is_muted(), radio);
        }
        if core::mem::take(&mut speaker.is_lost) {
            has_radio = starts < RADIO_STARTS && start_radio(radio, host, screen, &mut output, &mut speaker.player);
            starts += 1;
        }

        if is_due(now, &mut picture_due, PICTURE_PERIOD) {
            draw(speaker, screen);
        }
        if is_due(now, &mut counters_due, COUNTERS_PERIOD) {
            write_counters(speaker, &output, radio, idle, &mut written);
            idle = 0;
        }
        if !is_busy {
            let sleep = Stopwatch::start();
            cpu::wait();
            idle += sleep.microseconds();
        }
    }

    write_counters(speaker, &output, radio, idle, &mut written);
    keeper.finish(&speaker.product);
    leave_alarm(&speaker.product);
    board::recorder::close();
    screen.show(None);
    output.close();
    // What standby can switch off depends on the radio surviving this.
    note(Note::AnswersWithMainPower, radio.answers().into());
    pins::set_main_power(false);
    time::wait_ms(500);
    note(Note::AnswersWithoutMainPower, radio.answers().into());
    radio.stop();
    end
}

struct Context {
    screen: Screen,
    end: End,
}

const PAINT: u32 = 0x5AC3_A53C;

// Clears the memory that has to start at zero, paints the rest up to the stack, then goes on.
// Those of the compiler take a kilobyte and a half. A copy goes forward, by eight words when both
// ends are aligned; only a move whose end begins inside of its source goes backward.
global_asm!(
    ".arm",
    ".global memmove, __aeabi_memmove, __aeabi_memmove4, __aeabi_memmove8",
    ".global memcpy, __aeabi_memcpy, __aeabi_memcpy4, __aeabi_memcpy8",
    ".irp name, memmove, __aeabi_memmove, __aeabi_memmove4, __aeabi_memmove8",
    ".type \\name, %function",
    "\\name:",
    ".endr",
    "sub r3, r0, r1",
    "cmp r3, r2",
    "bhs memcpy",
    "1: subs r2, r2, #1",
    "ldrbhs r3, [r1, r2]",
    "strbhs r3, [r0, r2]",
    "bhi 1b",
    "bx lr",
    ".irp name, memcpy, __aeabi_memcpy, __aeabi_memcpy4, __aeabi_memcpy8",
    ".type \\name, %function",
    "\\name:",
    ".endr",
    "push {{r0, r4-r10, lr}}",
    "orr r3, r0, r1",
    "tst r3, #3",
    "bne 3f",
    "1: subs r2, r2, #32",
    "ldmiahs r1!, {{r3-r10}}",
    "stmiahs r0!, {{r3-r10}}",
    "bhs 1b",
    "add r2, r2, #32",
    "2: subs r2, r2, #4",
    "ldrhs r3, [r1], #4",
    "strhs r3, [r0], #4",
    "bhs 2b",
    "add r2, r2, #4",
    "3: subs r2, r2, #1",
    "ldrbhs r3, [r1], #1",
    "strbhs r3, [r0], #1",
    "bhi 3b",
    "pop {{r0, r4-r10, pc}}",
);

global_asm!(
    ".section .text.entry, \"ax\"",
    ".arm",
    ".global entry",
    "entry:",
    "push {{r4-r11, lr}}",
    "sub sp, sp, #4",
    "ldr r0, =low_start",
    "ldr r1, =low_end",
    "ldr r3, =low_load",
    "1: cmp r0, r1",
    "ldrlo r2, [r3], #4",
    "strlo r2, [r0], #4",
    "blo 1b",
    "mov r2, #0",
    "ldr r0, =zeroed_start",
    "ldr r1, =zeroed_end",
    "1: cmp r0, r1",
    "strlo r2, [r0], #4",
    "blo 1b",
    // Only now: the code copied above was loaded there.
    "ldr r0, =late_start",
    "ldr r1, =late_end",
    "1: cmp r0, r1",
    "strlo r2, [r0], #4",
    "blo 1b",
    "ldr r0, =program_end",
    "ldr r2, ={paint}",
    "2: cmp r0, sp",
    "strlo r2, [r0], #4",
    "blo 2b",
    "bl {main}",
    "add sp, sp, #4",
    "pop {{r4-r11, pc}}",
    ".ltorg",
    main = sym main,
    paint = const PAINT,
);

/// Bytes under the stack that nothing ever used.
fn stack_left() -> u32 {
    unsafe extern "C" {
        #[link_name = "program_end"]
        static START: u32;
    }
    let start = &raw const START;
    // SAFETY: from the end of the program's memory to the stack, which ends the search at the latest.
    4 * (0..).take_while(|&i| unsafe { start.add(i).read_volatile() } == PAINT).count() as u32
}

extern "C" fn main() {
    let registers = cpu::Registers::save();
    let interrupts = Interrupts::install();
    cpu::enable_caches();
    cpu::full_speed();
    log::start();
    inputs::prepare();
    let mut context = Context { screen: Screen { lines: Sm1640::new(Leds::claim()), shown: None }, end: End::Restart };
    let mut has_crashed = false;
    if interrupts.start() {
        if let Some(crash) = rescue::guard(program, &mut context, code()) {
            interrupts.stop();
            clean_up(&crash);
            has_crashed = true;
        }
    } else {
        note(Note::NoTick, 0);
    }
    note(Note::StackLeft, stack_left());
    note(Note::Ended, 0);
    interrupts.stop();
    cpu::disable_caches();
    registers.restore();
    if power::is_installed() {
        match context.end {
            _ if has_crashed => power::start_again(),
            End::Off if !inputs::plugged_in() => power::off(),
            _ => power::restart(),
        }
    }
    interrupts.give_back();
}

extern "C" fn program(context: &mut Context) {
    pins::set_main_power(true);
    pins::set_amplifier(false);
    for value in sound::state() {
        note(Note::SoundRegister, value);
    }
    for bits in board::silence_microphone() {
        note(Note::MicrophoneBefore, bits);
    }
    // SAFETY: called once.
    let (host, speaker, radio) = unsafe { (HOST.take(), SPEAKER.take(), RADIO.take()) };
    context.end = run(host, speaker, radio, &mut context.screen);
}

/// Tells what happened, silent and with the radio off. The tick is stopped. Not inlined:
/// `main` stays on the stack under everything else.
#[inline(never)]
fn clean_up(crash: &Crash) {
    pins::set_amplifier(false);
    pins::set_radio(false);
    note(Note::Crash, crash.cause as u32);
    note(Note::CrashPlace, crash.place);
    for place in crash.trail.into_iter().filter(|&place| place != 0) {
        note(Note::CrashTrail, place);
    }
    let mut screen = Screen { lines: Sm1640::new(Leds::claim()), shown: None };
    screen.show_number(5);
    time::delay_ms(3_000);
    screen.show(None);
    pins::set_main_power(false);
}

/// Where the instructions of the program are.
fn code() -> core::ops::Range<u32> {
    unsafe extern "C" {
        #[link_name = "code_start"]
        static START: u32;
        #[link_name = "code_end"]
        static END: u32;
    }
    &raw const START as u32..&raw const END as u32
}
