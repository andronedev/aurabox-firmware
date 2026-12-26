//! What the box remembers once switched off, as one page of the flash.
//!
//! Pages are written one after the other in two blocks, so that a power cut never costs
//! more than the last change, and that a block is only erased once in 16 changes.

use display::Color;

use crate::clock::Alarm;
use crate::control::View;
use crate::phones::{MOST, Phones, Saved};

pub const PAGE: usize = 256;
/// Two blocks of 16.
pub const PAGES: usize = 32;
pub const PAGES_OF_A_BLOCK: usize = 16;
const TAG: [u8; 4] = *b"AUR2";
const PHONES: usize = 16;
const PHONE: usize = 22;
/// After the phones. A page written before they existed has zeros there.
const MORE: usize = PHONES + MOST * PHONE;
const CHECK: usize = PAGE - 4;

/// Everything but the phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub volume: u8,
    pub sound: u8,
    pub view: View,
    pub brightness: u8,
    pub lamp: Color,
    pub alarm: Alarm,
    pub has_12_hours: bool,
    pub is_fahrenheit: bool,
}

pub fn write(page: &mut [u8; PAGE], number: u32, settings: Settings, phones: &Phones) {
    page.fill(0);
    page[..4].copy_from_slice(&TAG);
    page[4..8].copy_from_slice(&number.to_le_bytes());
    let view = View::ALL.iter().position(|view| *view == settings.view).unwrap_or(0) as u8;
    let values = [settings.volume, settings.sound, view, settings.brightness, settings.lamp as u8];
    page[8..13].copy_from_slice(&values);
    for (place, phone) in page[PHONES..].chunks_exact_mut(PHONE).zip(phones.save()) {
        place.copy_from_slice(&phone);
    }
    let Alarm { is_on, hour, minute, scene } = settings.alarm;
    let more = [is_on.into(), hour, minute, scene, settings.has_12_hours.into(), settings.is_fahrenheit.into()];
    page[MORE..MORE + 6].copy_from_slice(&more);
    let sum = sum(&page[..CHECK]);
    page[CHECK..].copy_from_slice(&sum.to_le_bytes());
}

/// The number of a page that is whole: the highest is the last written.
pub fn number(page: &[u8; PAGE]) -> Option<u32> {
    let is_whole = page[..4] == TAG && page[CHECK..] == sum(&page[..CHECK]).to_le_bytes();
    is_whole.then(|| u32::from_le_bytes([page[4], page[5], page[6], page[7]]))
}

/// What a whole page says.
pub fn read(page: &[u8; PAGE]) -> (Settings, Phones) {
    let settings = Settings {
        volume: page[8],
        sound: page[9],
        view: View::ALL[usize::from(page[10]) % View::ALL.len()],
        brightness: page[11],
        lamp: Color::from_bits(page[12]).unwrap_or(Color::White),
        alarm: Alarm {
            is_on: page[MORE] == 1,
            hour: page[MORE + 1] % 24,
            minute: page[MORE + 2] % 60,
            scene: page[MORE + 3],
        },
        has_12_hours: page[MORE + 4] == 1,
        is_fahrenheit: page[MORE + 5] == 1,
    };
    let mut saved: Saved = [[0; PHONE]; MOST];
    for (phone, place) in saved.iter_mut().zip(page[PHONES..].chunks_exact(PHONE)) {
        phone.copy_from_slice(place);
    }
    (settings, Phones::load(&saved))
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(1, |sum, byte| sum.rotate_left(5).wrapping_mul(31).wrapping_add(u32::from(*byte)))
}

#[cfg(test)]
mod tests {
    use bluetooth::{Address, LinkKey};

    use super::*;

    #[test]
    fn what_is_written_is_read_again_and_a_damaged_page_is_refused() {
        let mut phones = Phones::new();
        for n in 1..=8 {
            phones.remember(Address([n; 6]), LinkKey([n; 16]));
        }
        let settings = Settings {
            volume: 40,
            sound: 1,
            view: View::Song,
            brightness: 3,
            lamp: Color::Blue,
            alarm: Alarm { is_on: true, hour: 23, minute: 59, scene: 3 },
            has_12_hours: true,
            is_fahrenheit: true,
        };
        let mut page = [0xFF; PAGE];
        assert_eq!(number(&page), None);
        write(&mut page, 77, settings, &phones);
        assert_eq!(number(&page), Some(77));
        let (found, known) = read(&page);
        assert_eq!(found, settings);
        assert_eq!(known.save(), phones.save());
        for bit in 0..PAGE * 8 {
            page[bit / 8] ^= 1 << (bit % 8);
            assert_eq!(number(&page), None, "bit {bit}");
            page[bit / 8] ^= 1 << (bit % 8);
        }
        // A power cut in the middle of a write leaves the end as erased.
        for end in 0..PAGE {
            let mut cut = page;
            cut[end..].fill(0xFF);
            assert!(number(&cut).is_none(), "cut at {end}");
        }
    }
}
