//! The phones the box knows, the last used first.

use bluetooth::{Address, LinkKey};

pub const MOST: usize = 8;
/// What a phone takes once saved: its address, then its key.
const SAVED: usize = 6 + 16;
pub type Saved = [[u8; SAVED]; MOST];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Phone {
    address: Address,
    key: LinkKey,
}

#[derive(Default)]
pub struct Phones {
    known: [Option<Phone>; MOST],
}

impl Phones {
    pub const fn new() -> Self {
        Self { known: [None; MOST] }
    }

    pub fn save(&self) -> Saved {
        self.known.map(|phone| {
            let mut bytes = [0; SAVED];
            if let Some(phone) = phone {
                bytes[..6].copy_from_slice(&phone.address.0);
                bytes[6..].copy_from_slice(&phone.key.0);
            }
            bytes
        })
    }

    pub fn load(saved: &Saved) -> Self {
        let mut phones = Self::new();
        for bytes in saved.iter().rev().filter(|bytes| bytes[..6] != [0; 6]) {
            let (mut address, mut key) = ([0; 6], [0; 16]);
            address.copy_from_slice(&bytes[..6]);
            key.copy_from_slice(&bytes[6..]);
            phones.remember(Address(address), LinkKey(key));
        }
        phones
    }

    pub fn is_empty(&self) -> bool {
        self.known[0].is_none()
    }

    pub fn key(&self, address: Address) -> Option<LinkKey> {
        self.known.iter().flatten().find(|phone| phone.address == address).map(|phone| phone.key)
    }

    /// The `rank`th most recently used.
    pub fn get(&self, rank: usize) -> Option<Address> {
        self.known.get(rank)?.map(|phone| phone.address)
    }

    /// Adds a phone or its new key; the phone used the longest ago makes room.
    pub fn remember(&mut self, address: Address, key: LinkKey) {
        self.put_first(Phone { address, key });
    }

    pub fn used(&mut self, address: Address) {
        if let Some(key) = self.key(address) {
            self.put_first(Phone { address, key });
        }
    }

    pub fn forget_all(&mut self) {
        self.known = [None; MOST];
    }

    fn put_first(&mut self, phone: Phone) {
        let last = self
            .known
            .iter()
            .position(|known| known.is_none_or(|known| known.address == phone.address))
            .unwrap_or(MOST - 1);
        self.known.copy_within(..last, 1);
        self.known[0] = Some(phone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_used_comes_first_and_the_oldest_leaves() {
        let phone = |n: u8| (Address([n; 6]), LinkKey([n; 16]));
        let mut phones = Phones::new();
        for n in 0..=MOST as u8 {
            let (address, key) = phone(n);
            phones.remember(address, key);
        }
        assert_eq!(phones.key(phone(0).0), None);
        assert_eq!(phones.key(phone(1).0), Some(phone(1).1));
        phones.used(phone(1).0);
        assert_eq!(phones.get(0), Some(phone(1).0));
        assert_eq!(phones.get(1), Some(phone(MOST as u8).0));
        assert_eq!((0..=MOST).filter_map(|rank| phones.get(rank)).count(), MOST);
        let loaded = Phones::load(&phones.save());
        assert!((0..MOST).all(|rank| loaded.get(rank) == phones.get(rank)));
        assert_eq!(loaded.key(phone(1).0), Some(phone(1).1));
        assert!(Phones::load(&Phones::new().save()).is_empty());
        phones.remember(phone(1).0, LinkKey([99; 16]));
        assert_eq!(phones.key(phone(1).0), Some(LinkKey([99; 16])));
        assert_eq!((0..=MOST).filter_map(|rank| phones.get(rank)).count(), MOST);
    }
}
