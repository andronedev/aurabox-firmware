//! Large values kept out of the stack.

use core::cell::UnsafeCell;

/// Used by the program only, never by an interrupt.
pub struct Global<T>(UnsafeCell<T>);

// SAFETY: there is one thread, and interrupts do not know these values.
unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// `act` must not come back to the same value.
    pub fn with<R>(&self, act: impl FnOnce(&mut T) -> R) -> R {
        // SAFETY: see above; no caller nests the use of one value.
        act(unsafe { &mut *self.0.get() })
    }

    /// Lends the value for as long as the program runs.
    ///
    /// # Safety
    /// To call once.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn take(&'static self) -> &'static mut T {
        // SAFETY: the only borrow, says the caller.
        unsafe { &mut *self.0.get() }
    }
}
