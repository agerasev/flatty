#[cfg(feature = "alloc")]
use crate::bytes::Aligned;
#[cfg(all(feature = "alloc", target_has_atomic = "ptr"))]
use alloc::sync::Arc;
#[cfg(feature = "alloc")]
use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::{
    cell::{Ref, RefMut},
    marker::PhantomData,
    mem::{ManuallyDrop, MaybeUninit},
    ops::{Deref, DerefMut},
    pin::Pin,
};
use flatty_base::{
    emplacer::Emplacer,
    error::Error,
    traits::{AsBytes, Flat, FlatDefault},
};

/// A pointer with stable access to its target.
///
/// # Safety
///
/// While the pointer is stored in the wrapper, dereferencing it must preserve
/// the target address, alignment, metadata and contents, except for changes
/// made through the pointer's own mutable reference.
pub unsafe trait TrustedRef: Deref {}

/// A smart pointer to storage containing a validated flat value.
pub struct FlatWrap<F: Flat + ?Sized, P: TrustedRef> {
    pointer: P,
    _ghost: PhantomData<F>,
}

impl<F: Flat + ?Sized, P: TrustedRef> FlatWrap<F, P> {
    /// # Safety
    ///
    /// The backing storage must contain a valid `F`.
    pub unsafe fn from_wrapped_bytes_unchecked(pointer: P) -> Self {
        Self {
            pointer,
            _ghost: PhantomData,
        }
    }

    pub fn into_inner(self) -> P {
        self.pointer
    }
}

impl<F: Flat + ?Sized, P: TrustedRef<Target = [u8]>> FlatWrap<F, P> {
    pub fn from_wrapped_bytes(pointer: P) -> Result<Self, Error> {
        F::validate(&pointer)?;
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }
}

impl<F: AsBytes + ?Sized, P: TrustedRef<Target = [u8]> + DerefMut> FlatWrap<F, P> {
    /// Initialize a value in a buffer of initialized bytes.
    pub fn new_in_place_bytes(mut pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, Error> {
        F::new_in_place_bytes(&mut pointer, emplacer)?;
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }
}

impl<F: Flat + ?Sized, P: TrustedRef<Target = [MaybeUninit<u8>]> + DerefMut> FlatWrap<F, P> {
    pub fn new_in_place(mut pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, Error> {
        F::new_in_place(&mut pointer, emplacer)?;
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }

    pub fn default_in_place(pointer: P) -> Result<Self, Error>
    where
        F: FlatDefault,
    {
        Self::new_in_place(pointer, F::default_emplacer())
    }
}

// Separate implementations keep the initialized buffer's invariant intact:
// only AsBytes values can be mutated through it.
trait Storage<F: Flat + ?Sized> {
    unsafe fn get_flat(&self) -> &F;
}
trait StorageMut<F: Flat + ?Sized>: Storage<F> {
    unsafe fn get_flat_mut(&mut self) -> &mut F;
}

impl<F: Flat + ?Sized> Storage<F> for [MaybeUninit<u8>] {
    unsafe fn get_flat(&self) -> &F {
        unsafe { F::from_uninit_bytes_unchecked(self) }
    }
}
impl<F: Flat + ?Sized> StorageMut<F> for [MaybeUninit<u8>] {
    unsafe fn get_flat_mut(&mut self) -> &mut F {
        unsafe { F::from_mut_uninit_bytes_unchecked(self) }
    }
}
impl<F: Flat + ?Sized> Storage<F> for [u8] {
    unsafe fn get_flat(&self) -> &F {
        unsafe { F::from_bytes_unchecked(self) }
    }
}
impl<F: AsBytes + ?Sized> StorageMut<F> for [u8] {
    unsafe fn get_flat_mut(&mut self) -> &mut F {
        unsafe { F::from_mut_bytes_unchecked(self) }
    }
}

impl<F: Flat + ?Sized, P: TrustedRef> Deref for FlatWrap<F, P>
where
    P::Target: Storage<F>,
{
    type Target = F;
    fn deref(&self) -> &F {
        unsafe { self.pointer.get_flat() }
    }
}

impl<F: Flat + ?Sized, P: TrustedRef + DerefMut> DerefMut for FlatWrap<F, P>
where
    P::Target: StorageMut<F>,
{
    fn deref_mut(&mut self) -> &mut F {
        unsafe { self.pointer.get_flat_mut() }
    }
}

unsafe impl<T: ?Sized> TrustedRef for &T {}
unsafe impl<T: ?Sized> TrustedRef for &mut T {}
unsafe impl<P: TrustedRef> TrustedRef for Pin<P> {}
unsafe impl<T: ?Sized> TrustedRef for ManuallyDrop<T> {}
unsafe impl<T: ?Sized> TrustedRef for Ref<'_, T> {}
unsafe impl<T: ?Sized> TrustedRef for RefMut<'_, T> {}
#[cfg(feature = "alloc")]
unsafe impl<T: ?Sized> TrustedRef for Box<T> {}
#[cfg(feature = "alloc")]
unsafe impl<T: ?Sized> TrustedRef for Rc<T> {}
#[cfg(all(feature = "alloc", target_has_atomic = "ptr"))]
unsafe impl<T: ?Sized> TrustedRef for Arc<T> {}
#[cfg(feature = "alloc")]
unsafe impl<T> TrustedRef for Vec<T> {}
#[cfg(feature = "alloc")]
unsafe impl<T> TrustedRef for Aligned<T> {}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::{bytes::Aligned, vec::FlatVec};
    use flatty_base::traits::FlatValidate;

    #[test]
    fn initialized_native_storage() {
        let bytes = Aligned::zeroed(4, 4);
        let mut wrap = FlatWrap::<u32, _>::new_in_place_bytes(bytes, 11u32).unwrap();
        *wrap += 1;
        let mut wrap = FlatWrap::<u32, _>::from_wrapped_bytes(wrap.into_inner()).unwrap();
        *wrap += 1;
        assert_eq!(&*wrap.into_inner(), &13u32.to_ne_bytes());
    }

    #[test]
    fn wrapped_vec() {
        let mut wrap = FlatWrap::<FlatVec<u8, u16>, _>::default_in_place(Aligned::new(2 + 4, 2)).unwrap();

        assert_eq!(wrap.capacity(), 4);
        assert_eq!(wrap.len(), 0);
        assert_eq!(wrap.remaining(), 4);

        wrap.push_slice(&[1, 2]).unwrap();
        assert_eq!(wrap.len(), 2);
        assert_eq!(wrap.remaining(), 2);
        assert_eq!(wrap.as_slice(), [1, 2].as_slice());

        wrap.push_slice(&[3, 4]).unwrap();
        assert_eq!(wrap.len(), 4);
        assert_eq!(wrap.remaining(), 0);
        assert_eq!(wrap.as_slice(), [1, 2, 3, 4].as_slice());

        let bytes = wrap.into_inner();
        // Both the length and all four u8 slots were written.
        assert_eq!(
            unsafe { FlatVec::<u8, u16>::from_uninit_bytes(&bytes) }.unwrap().as_slice(),
            [1, 2, 3, 4]
        );
    }
}
