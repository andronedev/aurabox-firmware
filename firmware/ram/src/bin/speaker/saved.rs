//! What is kept from one run to the next. In RAM for now: `tools/run_ram.py` reads it
//! at the end and puts it back before the next run.

use product::phones::{Phones, Saved};

use crate::cell::Global;

const MAGIC: u32 = u32::from_le_bytes(*b"AUR1");

#[repr(C)]
struct Memory {
    magic: u32,
    phones: Saved,
}

#[unsafe(link_section = ".saved")]
static MEMORY: Global<Memory> = Global::new(Memory { magic: 0, phones: [[0; 22]; 8] });

pub fn load() -> Phones {
    MEMORY.with(|memory| if memory.magic == MAGIC { Phones::load(&memory.phones) } else { Phones::new() })
}

pub fn store(phones: &Phones) {
    MEMORY.with(|memory| *memory = Memory { magic: MAGIC, phones: phones.save() });
}
