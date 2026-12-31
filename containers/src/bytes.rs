use alloc::alloc::{handle_alloc_error, Allocator, Global, Layout};
use core::{
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
    ptr::NonNull,
    slice,
};

/// An aligned allocation. Only the initialized form exposes a slice of `u8`.
pub struct Aligned<T = MaybeUninit<u8>> {
    data: NonNull<T>,
    layout: Layout,
}

impl Aligned {
    /// Allocate storage suitable for in-place construction.
    pub fn new(size: usize, align: usize) -> Self {
        let layout = Layout::from_size_align(size, align).unwrap();
        let data = Global.allocate(layout).unwrap_or_else(|_| handle_alloc_error(layout));
        Self {
            data: data.cast(),
            layout,
        }
    }
}

impl Aligned<u8> {
    /// Allocate an initialized byte buffer.
    pub fn zeroed(size: usize, align: usize) -> Self {
        let layout = Layout::from_size_align(size, align).unwrap();
        let data = Global.allocate_zeroed(layout).unwrap_or_else(|_| handle_alloc_error(layout));
        Self {
            data: data.cast(),
            layout,
        }
    }

    pub fn from_slice(src: &[u8], align: usize) -> Self {
        let mut storage = Self::zeroed(src.len(), align);
        storage.copy_from_slice(src);
        storage
    }
}

impl<T> Aligned<T> {
    pub fn layout(&self) -> Layout {
        self.layout
    }
}

impl<T> Drop for Aligned<T> {
    fn drop(&mut self) {
        // Global handles zero-sized layouts too. The constructors retain the
        // exact layout used for the allocation.
        unsafe { Global.deallocate(self.data.cast(), self.layout) };
    }
}

impl<T> AsRef<[T]> for Aligned<T> {
    fn as_ref(&self) -> &[T] {
        unsafe { slice::from_raw_parts(self.data.as_ptr(), self.layout.size()) }
    }
}
impl<T> AsMut<[T]> for Aligned<T> {
    fn as_mut(&mut self) -> &mut [T] {
        unsafe { slice::from_raw_parts_mut(self.data.as_ptr(), self.layout.size()) }
    }
}

impl<T> Deref for Aligned<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.as_ref()
    }
}
impl<T> DerefMut for Aligned<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        self.as_mut()
    }
}

unsafe impl<T: Send> Send for Aligned<T> {}
unsafe impl<T: Sync> Sync for Aligned<T> {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_allocations_preserve_requested_alignment() {
        let empty = Aligned::new(0, 64);
        assert!(empty.is_empty());
        assert_eq!(empty.as_ptr().align_offset(64), 0);
        let zeroed = Aligned::zeroed(0, 32);
        assert!(zeroed.is_empty());
        assert_eq!(zeroed.as_ptr().align_offset(32), 0);
    }
}
