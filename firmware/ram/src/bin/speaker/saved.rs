//! What is kept from one run to the next: in the flash when the box started by itself.
//! When a computer started the program, in RAM: `tools/run_ram.py` reads the phones at
//! the end and puts them back before the next run.

use board::flash::{BLOCK, Flash, SETTINGS, Tries};
use board::power;
use product::Product;
use product::kept::{self, PAGE, PAGES, PAGES_OF_A_BLOCK, Settings};
use product::phones::{Phones, Saved};

use crate::cell::Global;
use crate::log::{Note, note};

const MAGIC: u32 = u32::from_le_bytes(*b"AUR1");
/// A change has to last this long to be written.
const PATIENCE: u32 = 5_000;

#[repr(C)]
struct Memory {
    magic: u32,
    phones: Saved,
}

#[unsafe(link_section = ".saved")]
static MEMORY: Global<Memory> = Global::new(Memory { magic: 0, phones: [[0; 22]; 8] });
/// Written before it is read.
#[unsafe(link_section = ".page")]
static PAGE_NOW: Global<[u8; PAGE]> = Global::new([0; PAGE]);

pub struct Keeper {
    is_installed: bool,
    /// The number of the last page written, and where the next one goes.
    number: u32,
    next: usize,
    kept: Settings,
    /// Changed, and since when.
    seen: Settings,
    since: u32,
    is_late: bool,
}

fn address(page: usize) -> u32 {
    SETTINGS.start + (page * PAGE) as u32
}

impl Keeper {
    /// Gives the product what it knew. Not inlined, as the rest: the copies would stay on
    /// the stack of the caller.
    #[inline(never)]
    pub fn load(product: &mut Product) -> Self {
        let is_installed = power::is_installed();
        let mut keeper = Self {
            is_installed,
            number: 0,
            next: 0,
            kept: product.settings(),
            seen: product.settings(),
            since: 0,
            is_late: false,
        };
        if !is_installed {
            MEMORY.with(|memory| {
                if memory.magic == MAGIC {
                    product.set_phones(Phones::load(&memory.phones));
                }
            });
        } else if let Ok(flash) = Flash::open(&mut Tries::default()) {
            PAGE_NOW.with(|page| keeper.find(&flash, page, product));
        }
        keeper.kept = product.settings();
        keeper.seen = keeper.kept;
        keeper
    }

    fn find(&mut self, flash: &Flash, page: &mut [u8; PAGE], product: &mut Product) {
        let mut last = None;
        for i in 0..PAGES {
            if flash.read(address(i), page).is_ok()
                && let Some(number) = kept::number(page)
                && last.is_none_or(|(highest, _)| number > highest)
            {
                last = Some((number, i));
            }
        }
        let Some((number, i)) = last else { return };
        (self.number, self.next) = (number, (i + 1) % PAGES);
        if flash.read(address(i), page).is_ok() {
            let (settings, phones) = kept::read(page);
            product.set_phones(phones);
            product.set_settings(settings);
        }
    }

    /// The phones changed: not to be lost.
    pub fn phones_changed(&mut self) {
        self.is_late = true;
    }

    /// To call now and then. A page takes 3 ms, which music does not notice; erasing a block
    /// waits for silence.
    pub fn tick(&mut self, now: u32, product: &Product, is_silent: bool) {
        let settings = product.settings();
        if settings != self.seen {
            (self.seen, self.since) = (settings, now);
        }
        if settings != self.kept && now.wrapping_sub(self.since) > PATIENCE {
            self.is_late = true;
        }
        if self.is_late && (is_silent || !self.next.is_multiple_of(PAGES_OF_A_BLOCK)) {
            self.write(product);
        }
    }

    /// Before the power goes off.
    pub fn finish(&mut self, product: &Product) {
        if self.is_late || product.settings() != self.kept {
            self.write(product);
        }
    }

    #[inline(never)]
    fn write(&mut self, product: &Product) {
        self.is_late = false;
        self.kept = product.settings();
        if !self.is_installed {
            MEMORY.with(|memory| *memory = Memory { magic: MAGIC, phones: product.phones().save() });
            return;
        }
        let Ok(flash) = Flash::open(&mut Tries::default()) else { return note(Note::KeptFault, 0) };
        PAGE_NOW.with(|page| {
            // A page that does not hold what it was given is left behind.
            for _ in 0..3 {
                kept::write(page, self.number + 1, self.kept, product.phones());
                let place = address(self.next);
                if self.next.is_multiple_of(PAGES_OF_A_BLOCK) {
                    debug_assert!(place.is_multiple_of(BLOCK));
                    _ = flash.erase(place);
                }
                _ = flash.write_page(place, page);
                self.next = (self.next + 1) % PAGES;
                if flash.read(place, page).is_ok() && kept::number(page) == Some(self.number + 1) {
                    self.number += 1;
                    return note(Note::Kept, self.number);
                }
            }
            note(Note::KeptFault, 1);
        });
    }
}
