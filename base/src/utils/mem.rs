use crate::{
    error::{Error, ErrorKind},
    traits::FlatLayout,
};
use core::mem::MaybeUninit;

/// Forget the initialization guarantee of a shared slice.
pub fn as_uninit_bytes(bytes: &[u8]) -> &[MaybeUninit<u8>] {
    // MaybeUninit<u8> has the same layout as u8. The borrow is read-only.
    unsafe { &*(bytes as *const [u8] as *const [MaybeUninit<u8>]) }
}

/// Check that memory size and alignment are suitable for `Self`.
pub fn check_align_and_min_size<T: FlatLayout + ?Sized>(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
    if bytes.as_ptr().try_cast_aligned::<T::AlignAs>().is_none() {
        Err(Error {
            kind: ErrorKind::BadAlign,
            pos: 0,
        })
    } else if bytes.len() < T::MIN_SIZE {
        Err(Error {
            kind: ErrorKind::InsufficientSize,
            pos: 0,
        })
    } else {
        Ok(())
    }
}
