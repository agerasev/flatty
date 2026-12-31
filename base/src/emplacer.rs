use crate::{
    error::Error,
    traits::{AsBytes, FlatSized, FlatUnsized},
    utils::mem::{check_align_and_min_size, slice_ptr_len},
};
use core::mem::MaybeUninit;

/// In-place initializer of a flat type.
///
/// Use [`from_fn`] to write a custom initializer for an [`AsBytes`] type in safe Rust.
///
/// # Safety
///
/// On success the entire value at the start of the supplied storage must be
/// valid for the metadata computed by `T::ptr_from_bytes`. Return a reference
/// to that value. For an [`AsBytes`] target, never deinitialize
/// any previously initialized byte, even on error or unwind.
pub unsafe trait Emplacer<T: FlatUnsized + ?Sized>: Sized {
    /// # Safety
    ///
    /// The slice must be aligned for `T` and contain at least `T::MIN_SIZE` bytes.
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut T, Error>;

    /// Apply initializer for uninitialized memory.
    fn emplace(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut T, Error> {
        check_align_and_min_size::<T>(bytes)?;
        unsafe { self.emplace_unchecked(bytes) }
    }

    /// Initialize an [`AsBytes`] value in an initialized byte buffer.
    ///
    /// An error may change the contents, but all bytes remain initialized.
    ///
    /// ```
    /// use flatty_base::emplacer::Emplacer;
    ///
    /// let mut bytes = [0; 2];
    /// let value = 42u8.emplace_bytes(&mut bytes).unwrap();
    /// *value += 1;
    /// assert_eq!(bytes, [43, 0]);
    /// ```
    ///
    /// Native integers also work when the buffer meets their alignment.
    ///
    /// ```
    /// use flatty_base::emplacer::Emplacer;
    /// #[repr(align(2))]
    /// struct Buffer([u8; 2]);
    /// let mut buf = Buffer([0; 2]);
    /// 42u16.emplace_bytes(&mut buf.0).unwrap();
    /// assert_eq!(buf.0, 42u16.to_ne_bytes());
    /// ```
    fn emplace_bytes(self, bytes: &mut [u8]) -> Result<&mut T, Error>
    where
        T: AsBytes,
    {
        // SAFETY: Emplacers for AsBytes targets preserve initialization on
        // every exit, and subsequent safe mutations of T preserve it too.
        let storage = unsafe { &mut *(bytes as *mut [u8] as *mut [MaybeUninit<u8>]) };
        self.emplace(storage)
    }
}

/// Create an initializer for an [`AsBytes`] type from a safe byte writer.
///
/// The writer receives the zeroed storage of `T`, including spare capacity for
/// dynamically sized types. After the writer succeeds, the destination is
/// validated before returning a mutable reference. On error the bytes remain
/// initialized, but their previous contents are not restored.
///
/// ```
/// use flatty_base::emplacer::{from_fn, Emplacer};
///
/// let init = from_fn::<[u8; 2]>(|bytes| {
///     bytes[1] = 9;
///     Ok(())
/// });
/// let mut buf = [1; 3];
/// init.emplace_bytes(&mut buf).unwrap();
/// assert_eq!(buf, [0, 9, 1]);
/// ```
pub fn from_fn<T: AsBytes + ?Sized>(write: impl FnOnce(&mut [u8]) -> Result<(), Error>) -> impl Emplacer<T> {
    FromFn(write)
}

struct FromFn<F>(F);

// SAFETY: The writer can only modify initialized bytes. Validation establishes
// the validity of the value at the start of the supplied storage.
unsafe impl<T: AsBytes + ?Sized, F: FnOnce(&mut [u8]) -> Result<(), Error>> Emplacer<T> for FromFn<F> {
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut T, Error> {
        // Compute the backing length from pointer metadata alone. A sized
        // value may occupy only a prefix of the caller's buffer.
        let target = unsafe { T::ptr_from_bytes(bytes as *mut _ as *mut [u8]) };
        let len = unsafe { slice_ptr_len(T::ptr_to_bytes(target)) };
        let storage = &mut bytes[..len];
        storage.fill(MaybeUninit::new(0));
        // SAFETY: Every byte in this range was just initialized.
        let initialized = unsafe { &mut *(storage as *mut [MaybeUninit<u8>] as *mut [u8]) };
        (self.0)(initialized)?;
        T::from_mut_bytes(initialized)
    }
}

/// Emplacer that cannot be instantiated and used as a placeholder for unused parameters.
pub enum NeverEmplacer {}

unsafe impl<T: FlatUnsized + ?Sized> Emplacer<T> for NeverEmplacer {
    unsafe fn emplace_unchecked(self, _: &mut [MaybeUninit<u8>]) -> Result<&mut T, Error> {
        unreachable!()
    }
}

unsafe impl<T: FlatSized> Emplacer<T> for T {
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut T, Error> {
        let ptr = Self::ptr_from_bytes(bytes as *mut _ as *mut [u8]);
        unsafe { ptr.write(self) };
        Ok(unsafe { &mut *ptr })
    }
}
