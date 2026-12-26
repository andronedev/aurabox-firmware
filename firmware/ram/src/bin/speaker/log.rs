//! What happens during a run, kept in RAM for `tools/run_ram.py`, which knows these
//! numbers by the names below.

use board::time;

use crate::cell::Global;

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Note {
    /// Bits of the microphone that were not off before the program started.
    MicrophoneBefore = 1,
    SoundRegister,
    RadioPort,
    RadioVersion,
    RadioSpeed,
    /// Times the flash was asked before it answered well, and its last wrong answer.
    FlashTries,
    FlashWrong,
    RadioPatch,
    RadioRefused,
    RadioStarted,
    RadioFault,
    /// Blocks taken in 20 ms: 20 with a clock of 120 MHz, 40 with 240.
    SoundOpened,
    SoundFault,
    SoundClosed,
    HostReady,
    HostUnreachable,
    HostLost,
    Connected,
    Disconnected,
    Secured,
    Paired,
    StreamConfigured,
    StreamStarted,
    StreamStopped,
    VolumeFromPhone,
    SerialOpened,
    HomeOpened,
    Power,
    Button,
    Battery,
    Temperature,
    Plugged,
    /// Counters, written every ten seconds and at the end.
    Idle,
    Packets,
    Missing,
    Damaged,
    Gaps,
    BlocksMissing,
    BytesLost,
    BytesSkipped,
    /// Times the interrupt of the radio never ended.
    RadioStorms,
    AnswersWithMainPower,
    AnswersWithoutMainPower,
    /// The interrupts do not work: nothing was tried.
    NoTick,
    /// See `board::rescue`.
    Crash,
    CrashPlace,
    CrashTrail,
    /// The settings went to the flash: the number of their page.
    Kept,
    KeptFault,
    /// In bytes, never used.
    StackLeft,
    /// 1 rings, 2 calls, 3 is under way.
    #[cfg_attr(not(feature = "calls"), expect(dead_code))]
    Call,
    #[cfg_attr(not(feature = "calls"), expect(dead_code))]
    Voice,
    Ended,
    /// The 3.5 mm input is played, or not any more.
    Input,
}

const MOST: usize = if cfg!(feature = "calls") { 46 } else { 126 };
/// Once full, the end of the log turns: the start and the last entries are kept.
const TURNING: usize = 30;
const MAGIC: u32 = u32::from_le_bytes(*b"LOG2");

#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    /// Hundredths of a second, and the note in the low byte.
    moment: u32,
    value: u32,
}

#[repr(C)]
struct Log {
    magic: u32,
    /// Entries written, those that others took the place of too.
    count: u32,
    /// `MOST` and `TURNING`, for who reads it.
    shape: [u32; 2],
    entries: [Entry; MOST],
}

#[unsafe(link_section = ".log")]
static LOG: Global<Log> =
    Global::new(Log { magic: 0, count: 0, shape: [0; 2], entries: [Entry { moment: 0, value: 0 }; MOST] });

/// Where the log is, at a place that `tools/run_ram.py` knows.
#[unsafe(link_section = ".place")]
static PLACE: Global<usize> = Global::new(0);

/// Forgets the last run.
pub fn start() {
    LOG.with(|log| {
        log.magic = MAGIC;
        log.count = 0;
        log.shape = [MOST as u32, TURNING as u32];
        // SAFETY: it is ours. Volatile: nothing in the program reads it.
        PLACE.with(|place| unsafe { core::ptr::write_volatile(place, &raw const *log as usize) });
    });
}

pub fn note(note: Note, value: u32) {
    LOG.with(|log| {
        let (count, start) = (log.count as usize, MOST - TURNING);
        let place = if count < MOST { count } else { start + (count - start) % TURNING };
        if let Some(entry) = log.entries.get_mut(place) {
            *entry = Entry { moment: time::now() / 10 << 8 | note as u32, value };
        }
        log.count += 1;
    });
}
