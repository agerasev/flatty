use crate::{
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatValidate, Portable, Unaligned},
};
use core::{
    marker::PhantomData,
    mem::{size_of, MaybeUninit},
    num::NonZero,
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

// These types have the integer's layout, but only some bit patterns are valid.
// Read the integer before forming any reference to the restricted type.
macro_rules! impl_checked {
    ($ty:ty, $repr:ty, $bits:ident => $valid:expr) => {
        unsafe impl FlatValidate for $ty {
            unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
                // SAFETY: validate_unchecked guarantees enough initialized bytes.
                // All bit patterns of the underlying integer are valid.
                let $bits = unsafe { bytes.as_ptr().cast::<$repr>().read_unaligned() };
                if $valid {
                    Ok(())
                } else {
                    Err(Error {
                        kind: ErrorKind::InvalidData,
                        pos: 0,
                    })
                }
            }
        }
        unsafe impl Flat for $ty {}
        unsafe impl AsBytes for $ty {}
    };
}

impl_checked!(bool, u8, bits => bits <= 1);
impl_checked!(char, u32, bits => char::from_u32(bits).is_some());
unsafe impl Unaligned for bool {}

macro_rules! impl_nonzero {
    ($($int:ty),*) => {
        $(impl_checked!(NonZero<$int>, $int, bits => bits != 0);)*
    };
}

impl_nonzero!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
unsafe impl Unaligned for NonZero<u8> {}
unsafe impl Unaligned for NonZero<i8> {}
unsafe impl Portable for NonZero<u8> {}
unsafe impl Portable for NonZero<i8> {}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::Wire;

    #[test]
    fn native_bool_accepts_exactly_zero_and_one() {
        let mut bytes = [0];
        let value = bool::from_mut_bytes(&mut bytes).unwrap();
        assert!(!*value);
        *value = true;
        assert_eq!(bytes, [1]);
        assert_eq!(bool::from_bytes(&bytes), Ok(&true));
        for invalid in 2..=u8::MAX {
            let error = <[bool; 2]>::validate(&[1, invalid]).unwrap_err();
            assert_eq!(
                error,
                Error {
                    kind: ErrorKind::InvalidData,
                    pos: 1
                }
            );
        }
    }

    #[test]
    fn native_char_rejects_surrogates_and_out_of_range_values() {
        for code in [0_u32, 0xD7FF, 0xD800, 0xDFFF, 0xE000, 0x10FFFF, 0x110000, u32::MAX] {
            let result = char::from_bytes(code.as_bytes());
            match char::from_u32(code) {
                Some(c) => {
                    assert_eq!(result, Ok(&c));
                    assert_eq!(c.as_bytes(), code.to_ne_bytes());
                }
                None => assert_eq!(result.unwrap_err().kind, ErrorKind::InvalidData),
            }
        }
    }

    #[test]
    fn nonzero_validation_uses_the_full_integer_width() {
        macro_rules! check {
            ($($int:ty),*) => {
                $(
                    let zero: $int = 0;
                    let error = NonZero::<$int>::validate(zero.as_bytes()).unwrap_err();
                    assert_eq!(error.kind, ErrorKind::InvalidData);
                    let high: $int = 1 << (<$int>::BITS - 1);
                    let value = NonZero::<$int>::from_bytes(high.as_bytes()).unwrap();
                    assert_eq!(value.get(), high);
                    assert_eq!(value.as_bytes(), high.to_ne_bytes());
                )*
            };
        }
        check!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
        assert_eq!(NonZero::<i8>::new(-1).unwrap().used_bytes(), [255]);
        assert_eq!(NonZero::<u8>::new(1).unwrap().used_bytes(), [1]);
    }
}
