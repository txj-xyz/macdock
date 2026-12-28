//! MacDock patch: `std::mem::DropGuard`, which is not stable in Rust 1.98 yet.

use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};

pub(crate) struct DropGuard<T, F: FnOnce(T)> {
    inner: ManuallyDrop<T>,
    f: ManuallyDrop<F>,
}

impl<T, F: FnOnce(T)> DropGuard<T, F> {
    pub(crate) fn new(inner: T, f: F) -> Self {
        Self {
            inner: ManuallyDrop::new(inner),
            f: ManuallyDrop::new(f),
        }
    }
}

impl<T, F: FnOnce(T)> Deref for DropGuard<T, F> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.inner
    }
}

impl<T, F: FnOnce(T)> DerefMut for DropGuard<T, F> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.inner
    }
}

impl<T, F: FnOnce(T)> Drop for DropGuard<T, F> {
    fn drop(&mut self) {
        // SAFETY: neither is touched again: `drop` runs once.
        let (inner, f) = unsafe { (ManuallyDrop::take(&mut self.inner), ManuallyDrop::take(&mut self.f)) };
        f(inner);
    }
}
