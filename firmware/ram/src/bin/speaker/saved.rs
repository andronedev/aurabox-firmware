//! What is kept from one run to the next. In RAM for now: `tools/run_ram.py` reads it
//! at the end and puts it back before the next run.

use product::Product;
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

/// Not inlined, as `store`: the copies would stay on the stack of the caller.
#[inline(never)]
pub fn load(product: &mut Product) {
    MEMORY.with(|memory| {
        if memory.magic == MAGIC {
            product.set_phones(Phones::load(&memory.phones));
        }
    });
}

#[inline(never)]
pub fn store(phones: &Phones) {
    MEMORY.with(|memory| *memory = Memory { magic: MAGIC, phones: phones.save() });
}
