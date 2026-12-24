//! A value shared with an interrupt. This processor is older than atomic
//! instructions, but a single access to a word is never cut in two.

use core::arch::asm;
use core::cell::UnsafeCell;

/// One side writes; adding to a value that both sides change is not safe.
pub struct Shared<T>(UnsafeCell<T>);

/// The compiler moves no memory access across this. `compiler_fence` would call a
/// function that does not exist for this processor.
#[inline(always)]
fn keep_order() {
    // SAFETY: no instruction.
    unsafe { asm!("", options(nostack, preserves_flags)) }
}

mod sealed {
    /// Read and written by one instruction.
    pub trait Word: Copy {}
    impl Word for bool {}
    impl Word for i16 {}
    impl Word for u32 {}
    impl Word for usize {}
}

// SAFETY: every access is one volatile instruction on a word, on a single core.
unsafe impl<T: sealed::Word> Sync for Shared<T> {}

impl<T: sealed::Word> Shared<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    #[inline(always)]
    pub fn get(&self) -> T {
        // SAFETY: see above.
        let value = unsafe { self.0.get().read_volatile() };
        keep_order();
        value
    }

    /// What was written before is seen by those who see this value.
    #[inline(always)]
    pub fn set(&self, value: T) {
        keep_order();
        // SAFETY: see above.
        unsafe { self.0.get().write_volatile(value) }
    }
}

#[cfg(target_arch = "arm")]
impl Shared<u32> {
    #[inline(always)]
    pub fn add(&self, more: u32) {
        self.set(self.get().wrapping_add(more));
    }
}
