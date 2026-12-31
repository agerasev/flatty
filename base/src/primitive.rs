use crate::{
    error::Error,
    traits::{AsBytes, Flat, FlatValidate, Portable, Unaligned},
};
use core::{
    marker::PhantomData,
    mem::{size_of, MaybeUninit},
};

/// Macro for implementing [`Flat`] for primitive types.
///
/// # Safety
///
/// `$ty` must be [`Sized`]` + `[`Copy`].
///
/// Every bit pattern must be valid and there must be no padding.
macro_rules! impl_flat_prim {
    ($ty:ty) => {
        unsafe impl FlatValidate for $ty {
            unsafe fn validate_unchecked(_: &[MaybeUninit<u8>]) -> Result<(), Error> {
                Ok(())
            }
        }
        unsafe impl Flat for $ty {}
        unsafe impl AsBytes for $ty {}
    };
}

impl_flat_prim!(());

impl_flat_prim!(u8);
impl_flat_prim!(u16);
impl_flat_prim!(u32);
impl_flat_prim!(u64);
impl_flat_prim!(u128);
impl_flat_prim!(usize);

impl_flat_prim!(i8);
impl_flat_prim!(i16);
impl_flat_prim!(i32);
impl_flat_prim!(i64);
impl_flat_prim!(i128);
impl_flat_prim!(isize);

impl_flat_prim!(f32);
impl_flat_prim!(f64);

unsafe impl<T: ?Sized> FlatValidate for PhantomData<T> {
    unsafe fn validate_unchecked(_: &[MaybeUninit<u8>]) -> Result<(), Error> {
        Ok(())
    }
}
unsafe impl<T: ?Sized> Flat for PhantomData<T> {}
unsafe impl<T: ?Sized> AsBytes for PhantomData<T> {}
unsafe impl<T: ?Sized> Unaligned for PhantomData<T> {}
unsafe impl<T: ?Sized> Portable for PhantomData<T> {}

unsafe impl<T: Flat, const N: usize> FlatValidate for [T; N] {
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        for i in 0..N {
            let start = i * size_of::<T>();
            unsafe { T::validate_unchecked(&bytes[start..start + size_of::<T>()]) }.map_err(|e| e.offset(start))?;
        }
        Ok(())
    }
}
unsafe impl<T: Flat, const N: usize> Flat for [T; N] {}
unsafe impl<T: AsBytes, const N: usize> AsBytes for [T; N] {}
unsafe impl<T: Unaligned, const N: usize> Unaligned for [T; N] {}
unsafe impl<T: Portable, const N: usize> Portable for [T; N] {}

// Native multi-byte numbers have target-dependent byte order and alignment.
unsafe impl Unaligned for () {}
unsafe impl Unaligned for u8 {}
unsafe impl Unaligned for i8 {}
unsafe impl Portable for () {}
unsafe impl Portable for u8 {}
unsafe impl Portable for i8 {}
