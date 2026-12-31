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

/// A flat value in its own aligned allocation, including any spare capacity.
///
/// Unlike a borrowed value, this can be moved without moving its backing bytes.
/// Use [`FlatWrap::into_inner`] to recover the allocation.
#[cfg(feature = "alloc")]
pub type FlatOwned<F> = FlatWrap<F, Aligned>;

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
    /// Validate initialized storage, returning its owner on failure.
    pub fn try_from_wrapped_bytes(pointer: P) -> Result<Self, (Error, P)> {
        if let Err(error) = F::validate(&pointer) {
            return Err((error, pointer));
        }
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }

    pub fn from_wrapped_bytes(pointer: P) -> Result<Self, Error> {
        Self::try_from_wrapped_bytes(pointer).map_err(|(error, _)| error)
    }
}

impl<F: Flat + ?Sized, P: TrustedRef<Target = [MaybeUninit<u8>]>> FlatWrap<F, P> {
    /// Validate and wrap storage that may contain uninitialized padding.
    /// On failure, return the original pointer so the owner can reclaim it.
    ///
    /// # Safety
    ///
    /// The initialization requirements of
    /// [`FlatValidate::validate_uninit`](flatty_base::traits::FlatValidate::validate_uninit)
    /// must hold, even when validation returns an error.
    pub unsafe fn try_from_wrapped_uninit_bytes(pointer: P) -> Result<Self, (Error, P)> {
        if let Err(error) = unsafe { F::validate_uninit(&pointer) } {
            return Err((error, pointer));
        }
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }
}

#[cfg(feature = "alloc")]
impl<F: Flat + ?Sized> FlatWrap<F, Aligned> {
    /// Allocate `bytes` bytes aligned for `F` and initialize the value there.
    /// The capacity includes headers and alignment padding.
    ///
    /// ```
    /// use flatty_containers::{flat_vec, vec::FlatVec, wrap::FlatOwned};
    ///
    /// let mut values = FlatOwned::<FlatVec<u8, u8>>::with_capacity(4, flat_vec![1, 2]).unwrap();
    /// values.push(3).unwrap();
    /// assert_eq!(values.as_slice(), [1, 2, 3]);
    /// ```
    pub fn with_capacity(bytes: usize, emplacer: impl Emplacer<F>) -> Result<Self, Error> {
        Self::new_in_place(Aligned::new(bytes, F::ALIGN), emplacer)
    }

    /// Copy the occupied part of a value, including any alignment padding,
    /// into independent storage. Spare capacity beyond this range is omitted.
    pub fn copy_from(value: &F) -> Self {
        let len = value.size().next_multiple_of(F::ALIGN);
        let mut storage = Aligned::new(len, F::ALIGN);
        storage.copy_from_slice(&value.as_uninit_bytes()[..len]);
        // SAFETY: Flat permits bytewise copying. FlatLayout guarantees that
        // this aligned prefix still represents the value, including DST tails.
        unsafe { Self::from_wrapped_bytes_unchecked(storage) }
    }
}

impl<F: AsBytes + ?Sized, P: TrustedRef<Target = [u8]> + DerefMut> FlatWrap<F, P> {
    /// Initialize a value, returning the owner if emplacement fails.
    /// The bytes stay initialized but their contents may change.
    pub fn try_new_in_place_bytes(mut pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, (Error, P)> {
        if let Err(error) = F::new_in_place_bytes(&mut pointer, emplacer) {
            return Err((error, pointer));
        }
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }

    /// Initialize a value in a buffer of initialized bytes.
    pub fn new_in_place_bytes(pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, Error> {
        Self::try_new_in_place_bytes(pointer, emplacer).map_err(|(error, _)| error)
    }

    /// Like [`Self::try_new_in_place_bytes`] using the default emplacer.
    pub fn try_default_in_place_bytes(pointer: P) -> Result<Self, (Error, P)>
    where
        F: FlatDefault,
    {
        Self::try_new_in_place_bytes(pointer, F::default_emplacer())
    }

    /// Initialize a default value in already initialized storage.
    pub fn default_in_place_bytes(pointer: P) -> Result<Self, Error>
    where
        F: FlatDefault,
    {
        Self::new_in_place_bytes(pointer, F::default_emplacer())
    }
}

impl<F: Flat + ?Sized, P: TrustedRef<Target = [MaybeUninit<u8>]> + DerefMut> FlatWrap<F, P> {
    /// Initialize a value, returning the owner if emplacement fails.
    /// On failure storage may be partially initialized.
    pub fn try_new_in_place(mut pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, (Error, P)> {
        if let Err(error) = F::new_in_place(&mut pointer, emplacer) {
            return Err((error, pointer));
        }
        Ok(unsafe { Self::from_wrapped_bytes_unchecked(pointer) })
    }

    pub fn new_in_place(pointer: P, emplacer: impl Emplacer<F>) -> Result<Self, Error> {
        Self::try_new_in_place(pointer, emplacer).map_err(|(error, _)| error)
    }

    /// Like [`Self::try_new_in_place`] using the default emplacer.
    pub fn try_default_in_place(pointer: P) -> Result<Self, (Error, P)>
    where
        F: FlatDefault,
    {
        Self::try_new_in_place(pointer, F::default_emplacer())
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
    fn own_aligned_storage_for_sized_and_unsized_values() {
        let word = FlatOwned::<u64>::with_capacity(8, 42u64).unwrap();
        assert_eq!(*word, 42);
        assert_eq!(word.into_inner().layout().align(), core::mem::align_of::<u64>());
        type Values = FlatOwned<FlatVec<u32, u8>>;
        assert!(Values::with_capacity(4, crate::flat_vec![1]).is_err());
        let mut values = Values::with_capacity(16, crate::flat_vec![1]).unwrap();
        values.push(2).unwrap();
        let saved = FlatOwned::copy_from(&*values);
        values[0] = 3;
        assert_eq!(saved.as_slice(), [1, 2]);
        assert_eq!(values.into_inner().len(), 16);
    }

    #[test]
    fn recover_initialized_owner_after_validation_and_emplacement() {
        type Values = FlatWrap<FlatVec<u8, u8>, Vec<u8>>;
        let bytes = Vec::from([9, 8, 7]);
        let address = bytes.as_ptr();
        let (_, bytes) = Values::try_from_wrapped_bytes(bytes).err().unwrap();
        assert_eq!(bytes.as_ptr(), address);
        assert_eq!(bytes, [9, 8, 7]);
        let (_, bytes) = Values::try_new_in_place_bytes(bytes, crate::flat_vec![1, 2, 3])
            .err()
            .unwrap();
        assert_eq!(bytes.as_ptr(), address);
        let (_, bytes) = FlatWrap::<[u8; 4], _>::try_default_in_place_bytes(bytes).err().unwrap();
        assert_eq!(bytes.as_ptr(), address);
        let value = Values::try_default_in_place_bytes(bytes).unwrap();
        assert!(value.is_empty());
        let bytes = value.into_inner();
        assert_eq!(bytes.as_ptr(), address);
    }

    #[test]
    fn recover_uninitialized_owner_after_emplacement() {
        let storage = Aligned::new(1, 4);
        let address = storage.as_ptr();
        let (_, storage) = FlatWrap::<u32, _>::try_default_in_place(storage).err().unwrap();
        assert_eq!(storage.as_ptr(), address);
        let (_, storage) = FlatWrap::<u32, _>::try_new_in_place(storage, 2u32).err().unwrap();
        assert_eq!(storage.as_ptr(), address);
        let value = FlatWrap::<u8, _>::try_new_in_place(storage, 3u8).map_err(|(e, _)| e).unwrap();
        assert_eq!(*value, 3);
    }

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
    fn copy_occupied_storage() {
        type Values = FlatVec<u8, u32>;
        let mut original = FlatWrap::<Values, _>::default_in_place_bytes(Aligned::zeroed(64, 4)).unwrap();
        original.push(7).unwrap();
        let saved = FlatWrap::copy_from(&*original);
        original[0] = 9;
        let storage = saved.into_inner();
        assert_eq!(storage.len(), 8);
        // SAFETY: This is an unchanged copy of a valid vector.
        let saved = unsafe { FlatWrap::<Values, _>::try_from_wrapped_uninit_bytes(storage) }
            .map_err(|(err, _)| err)
            .unwrap();
        assert_eq!(saved.as_slice(), [7]);
    }

    #[test]
    fn invalid_length_returns_storage() {
        let mut bytes = [MaybeUninit::new(0xff); 3];
        let address = bytes.as_ptr();
        // SAFETY: All bytes are initialized, including the invalid length.
        let result = unsafe { FlatWrap::<FlatVec<u8, u8>, _>::try_from_wrapped_uninit_bytes(&mut bytes[..]) };
        let (_, storage) = result.err().unwrap();
        assert_eq!(storage.as_ptr(), address);
        assert_eq!(storage.len(), 3);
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
