use alloc::alloc::{alloc, alloc_zeroed, dealloc, handle_alloc_error, Layout};
use core::{
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
    ptr::NonNull,
    slice,
};

/// An aligned allocation. Only the initialized form exposes a slice of `u8`.
pub struct AlignedBytes<T = MaybeUninit<u8>> {
    data: NonNull<T>,
    layout: Layout,
}

impl AlignedBytes {
    /// Allocate storage suitable for in-place construction.
    pub fn new(size: usize, align: usize) -> Self {
        Self::allocate(size, align, alloc)
    }
}

impl AlignedBytes<u8> {
    /// Allocate an initialized byte buffer.
    pub fn zeroed(size: usize, align: usize) -> Self {
        Self::allocate(size, align, alloc_zeroed)
    }

    pub fn from_slice(src: &[u8], align: usize) -> Self {
        let mut storage = Self::zeroed(src.len(), align);
        storage.copy_from_slice(src);
        storage
    }
}

impl<T> AlignedBytes<T> {
    // All constructors use a byte-sized T and an allocator appropriate for T.
    fn allocate(size: usize, align: usize, allocate: unsafe fn(Layout) -> *mut u8) -> Self {
        let layout = Layout::from_size_align(size, align).unwrap();
        let data = if size == 0 {
            // A non-null aligned sentinel for an empty slice, never dereferenced.
            NonNull::new(core::ptr::null_mut::<u8>().wrapping_add(align).cast()).unwrap()
        } else {
            NonNull::new(unsafe { allocate(layout) }.cast()).unwrap_or_else(|| handle_alloc_error(layout))
        };
        Self { data, layout }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }
}

impl<T> Drop for AlignedBytes<T> {
    fn drop(&mut self) {
        if self.layout.size() != 0 {
            unsafe { dealloc(self.data.as_ptr().cast(), self.layout) };
        }
    }
}

impl<T> AsRef<[T]> for AlignedBytes<T> {
    fn as_ref(&self) -> &[T] {
        unsafe { slice::from_raw_parts(self.data.as_ptr(), self.layout.size()) }
    }
}
impl<T> AsMut<[T]> for AlignedBytes<T> {
    fn as_mut(&mut self) -> &mut [T] {
        unsafe { slice::from_raw_parts_mut(self.data.as_ptr(), self.layout.size()) }
    }
}

impl<T> Deref for AlignedBytes<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.as_ref()
    }
}
impl<T> DerefMut for AlignedBytes<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        self.as_mut()
    }
}

unsafe impl<T: Send> Send for AlignedBytes<T> {}
unsafe impl<T: Sync> Sync for AlignedBytes<T> {}
