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
    RadioPatch,
    RadioRefused,
    RadioStarted,
    RadioFault,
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
    AnswersWithMainPower,
    AnswersWithoutMainPower,
    Ended,
}

const MOST: usize = 1_000;
const MAGIC: u32 = u32::from_le_bytes(*b"LOG1");

#[repr(C)]
struct Entry {
    ms: u32,
    note: u32,
    value: u32,
}

#[repr(C)]
struct Log {
    magic: u32,
    /// Entries asked for; those over `MOST` are not kept.
    count: u32,
    entries: [Entry; MOST],
}

#[unsafe(link_section = ".log")]
static LOG: Global<Log> =
    Global::new(Log { magic: 0, count: 0, entries: [const { Entry { ms: 0, note: 0, value: 0 } }; MOST] });

/// Forgets the last run.
pub fn start() {
    LOG.with(|log| {
        log.magic = MAGIC;
        log.count = 0;
    });
}

pub fn note(note: Note, value: u32) {
    LOG.with(|log| {
        if let Some(entry) = log.entries.get_mut(log.count as usize) {
            *entry = Entry { ms: time::now(), note: note as u32, value };
        }
        log.count += 1;
    });
}
