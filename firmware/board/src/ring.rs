//! A line between an interrupt and the program: one side writes, the other reads.

use core::cell::UnsafeCell;

use crate::shared::Shared;

/// Holds up to `N` values; `N` is a power of two.
pub struct Ring<T, const N: usize> {
    values: UnsafeCell<[T; N]>,
    /// How many were ever written and read; their difference is what waits.
    written: Shared<usize>,
    read: Shared<usize>,
}

// SAFETY: a value is only read once `written` says so and only written again once
// `read` says so; the methods ask for one writer and one reader.
unsafe impl<T: Send, const N: usize> Sync for Ring<T, N> {}

impl<T: Copy, const N: usize> Ring<T, N> {
    pub const fn new(value: T) -> Self {
        assert!(N.is_power_of_two());
        Self { values: UnsafeCell::new([value; N]), written: Shared::new(0), read: Shared::new(0) }
    }

    pub fn len(&self) -> usize {
        self.written.get().wrapping_sub(self.read.get())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn room(&self) -> usize {
        N - self.len()
    }

    /// For the one writer. Returns whether there was room.
    #[inline(always)]
    pub fn push(&self, value: T) -> bool {
        let written = self.written.get();
        if written.wrapping_sub(self.read.get()) == N {
            return false;
        }
        // SAFETY: the place is free, and there is a single writer.
        unsafe { self.values.get().cast::<T>().add(written % N).write(value) };
        self.written.set(written.wrapping_add(1));
        true
    }

    /// For the one reader.
    #[inline(always)]
    pub fn pop(&self) -> Option<T> {
        let read = self.read.get();
        if self.written.get() == read {
            return None;
        }
        // SAFETY: the value was written before `written` counted it.
        let value = unsafe { self.values.get().cast::<T>().add(read % N).read() };
        self.read.set(read.wrapping_add(1));
        Some(value)
    }

    /// For the one reader: forgets what waits.
    pub fn clear(&self) {
        self.read.set(self.written.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_out_in_order_around_the_end() {
        let ring = Ring::<u32, 8>::new(0);
        let (mut next, mut expected) = (0, 0);
        for turn in 0..100 {
            while ring.push(next) {
                next += 1;
            }
            assert_eq!((ring.len(), ring.room()), (8, 0));
            for _ in 0..turn % 8 {
                assert_eq!(ring.pop(), Some(expected));
                expected += 1;
            }
        }
        ring.clear();
        assert_eq!((ring.pop(), ring.room()), (None, 8));
    }
}
