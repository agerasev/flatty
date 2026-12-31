use crate::{
    emplacer::Emplacer,
    error::Error,
    utils::mem::{as_uninit_bytes, check_align_and_min_size},
};
use core::mem::{align_of, size_of, size_of_val_raw, MaybeUninit};

/// Layout and raw storage operations for sized and dynamically sized values.
///
/// # Safety
///
/// `ALIGN` and `align_of::<Self::AlignAs>()` must both equal the alignment of
/// `Self`. `MIN_SIZE` must account for all fields in the smallest valid value,
/// including final alignment. Converting suitable storage to a
/// pointer must preserve its address and provenance and produce valid metadata.
/// The complete Rust layout, including padding and spare capacity, must fit in
/// the supplied storage. Shared access must preclude mutation.
///
/// For a valid value, `size().next_multiple_of(Self::ALIGN)` must lie between
/// `MIN_SIZE` and the full storage size. Shortening the storage to this length
/// must preserve the value and its occupied size.
pub unsafe trait FlatLayout {
    /// Sized type with the same alignment as `Self`.
    type AlignAs: Sized;
    const ALIGN: usize = align_of::<Self::AlignAs>();
    const MIN_SIZE: usize;

    /// Occupied size, excluding unused capacity. For the entire backing
    /// range, including padding and spare capacity, use `size_of_val(self)`.
    fn size(&self) -> usize;

    /// Compute the target pointer from the storage address and length alone.
    ///
    /// # Safety
    ///
    /// Storage must be aligned and large enough. Its contents can be uninitialized.
    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self;

    /// Recover the backing range without reading any of the contents.
    ///
    /// # Safety
    ///
    /// The pointer must have valid layout and metadata, as returned by
    /// [`Self::ptr_from_bytes`]. The value may still be uninitialized.
    unsafe fn ptr_to_bytes(this: *mut Self) -> *mut [u8] {
        // Only the metadata is needed, even before emplacement.
        let len = unsafe { size_of_val_raw(this) };
        this.cast::<u8>().cast_slice(len)
    }

    /// # Safety
    ///
    /// The storage must be aligned, large enough and contain a valid `Self`.
    unsafe fn from_uninit_bytes_unchecked(bytes: &[MaybeUninit<u8>]) -> &Self {
        unsafe { &*Self::ptr_from_bytes(bytes as *const _ as *mut [u8]) }
    }

    /// # Safety
    ///
    /// The storage must be aligned, large enough and contain a valid `Self`.
    unsafe fn from_mut_uninit_bytes_unchecked(bytes: &mut [MaybeUninit<u8>]) -> &mut Self {
        unsafe { &mut *Self::ptr_from_bytes(bytes as *mut _ as *mut [u8]) }
    }

    /// # Safety
    ///
    /// The storage must be aligned, large enough and contain a valid `Self`.
    unsafe fn from_bytes_unchecked(bytes: &[u8]) -> &Self {
        unsafe { Self::from_uninit_bytes_unchecked(as_uninit_bytes(bytes)) }
    }

    /// The whole backing storage, including possibly uninitialized padding.
    fn as_uninit_bytes(&self) -> &[MaybeUninit<u8>] {
        unsafe { &*(Self::ptr_to_bytes(self as *const _ as *mut _) as *const [MaybeUninit<u8>]) }
    }

    /// # Safety
    ///
    /// The caller must preserve the validity of `self`, including all required
    /// initialized bytes, even on failure or panic.
    unsafe fn as_mut_uninit_bytes(&mut self) -> &mut [MaybeUninit<u8>] {
        unsafe { &mut *(Self::ptr_to_bytes(self) as *mut [MaybeUninit<u8>]) }
    }

    /// Construct an owned value from any emplacer for this sized type.
    ///
    /// ```
    /// use flatty_base::{emplacer::from_fn, traits::FlatLayout};
    ///
    /// let init = from_fn::<[u8; 2]>(|bytes| {
    ///     bytes.copy_from_slice(&[1, 2]);
    ///     Ok(())
    /// });
    /// assert_eq!(<[u8; 2]>::from_init(init).unwrap(), [1, 2]);
    /// ```
    fn from_init<I: Emplacer<Self>>(init: I) -> Result<Self, Error>
    where
        Self: Sized,
    {
        let mut value = MaybeUninit::<Self>::uninit();
        // SAFETY: The slice covers exactly the writable storage of value.
        // MaybeUninit<u8> permits the contents to be uninitialized.
        let storage = unsafe { core::slice::from_raw_parts_mut(value.as_mut_ptr().cast(), size_of::<Self>()) };
        init.emplace(storage)?;
        // SAFETY: Successful emplacement initialized a valid Self at the start of storage.
        Ok(unsafe { value.assume_init() })
    }

    /// Initialize a value in storage which may be uninitialized.
    fn new_in_place<I: Emplacer<Self>>(bytes: &mut [MaybeUninit<u8>], emplacer: I) -> Result<&mut Self, Error> {
        emplacer.emplace(bytes)
    }

    /// Replace a value in its current backing storage.
    ///
    /// # Safety
    ///
    /// The emplacer must leave a valid `Self` even if it fails or unwinds.
    /// For fallible initialization use [`Self::new_in_place`] on the original
    /// storage once the previous borrow has ended.
    unsafe fn assign_in_place<I: Emplacer<Self>>(&mut self, emplacer: I) -> Result<&mut Self, Error> {
        unsafe { emplacer.emplace_unchecked(self.as_mut_uninit_bytes()) }
    }
}

/// Runtime validation for flat types.
///
/// # Safety
///
/// Implementations must reject invalid representations before forming typed
/// references. They may inspect only the active fields, never padding or unused
/// storage. Success must establish validity given the initialization contract
/// of [`Self::validate_uninit`].
pub unsafe trait FlatValidate: FlatLayout {
    /// # Safety
    ///
    /// Same initialization requirements as [`Self::validate_uninit`]. The input
    /// must also meet the alignment and minimum size of this type.
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error>;

    /// Validate a raw pointer without interpreting padding as initialized bytes.
    ///
    /// # Safety
    ///
    /// The pointer must be aligned with valid metadata. Its backing range must
    /// be readable as a shared slice of `MaybeUninit<u8>` and satisfy the
    /// initialization requirements of [`Self::validate_uninit`].
    unsafe fn validate_ptr(this: *const Self) -> Result<(), Error> {
        let bytes = unsafe { Self::ptr_to_bytes(this as *mut _) };
        unsafe { Self::validate_unchecked(&*(bytes as *const [MaybeUninit<u8>])) }
    }

    /// Check layout and values without reading padding.
    ///
    /// # Safety
    ///
    /// All bytes required by the representation must be initialized, even for
    /// invalid values. This includes tags, lengths and the fields selected by
    /// them, plus any spare storage required to be initialized by the type.
    /// Initialization cannot be checked at runtime.
    unsafe fn validate_uninit(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        check_align_and_min_size::<Self>(bytes)?;
        unsafe { Self::validate_unchecked(bytes) }
    }

    /// Check an initialized byte slice for a valid representation.
    fn validate(bytes: &[u8]) -> Result<(), Error> {
        // Every input byte is initialized, irrespective of the selected layout.
        unsafe { Self::validate_uninit(as_uninit_bytes(bytes)) }
    }

    /// # Safety
    ///
    /// The initialization requirements of [`Self::validate_uninit`] must hold.
    unsafe fn from_uninit_bytes(bytes: &[MaybeUninit<u8>]) -> Result<&Self, Error> {
        unsafe { Self::validate_uninit(bytes)? };
        Ok(unsafe { Self::from_uninit_bytes_unchecked(bytes) })
    }

    /// # Safety
    ///
    /// The initialization requirements of [`Self::validate_uninit`] must hold.
    unsafe fn from_mut_uninit_bytes(bytes: &mut [MaybeUninit<u8>]) -> Result<&mut Self, Error> {
        unsafe { Self::validate_uninit(bytes)? };
        Ok(unsafe { Self::from_mut_uninit_bytes_unchecked(bytes) })
    }

    /// Borrow an initialized slice as a validated, read-only flat value.
    fn from_bytes(bytes: &[u8]) -> Result<&Self, Error> {
        unsafe { Self::from_uninit_bytes(as_uninit_bytes(bytes)) }
    }
}

/// A contiguous value with a stable representation on a given platform.
///
/// # Safety
///
/// The value must own no external resources and have no interior mutability.
/// It must support bytewise copying (including uninitialized padding) without
/// any drop obligations. All supertrait contracts must hold. Prefer `#[flat]`.
pub unsafe trait Flat: FlatValidate {}

/// Inspect the active variant of a flat enum without depending on its storage.
///
/// The generated enum views borrow the active fields. For a fieldless enum
/// the views are references to the enum itself.
pub trait FlatEnum: Flat {
    /// Discriminant of the active variant.
    type Tag: Flat + Copy + Eq;
    /// Shared view returned by [`Self::view`].
    type Ref<'a>
    where
        Self: 'a;
    /// Exclusive view returned by [`Self::view_mut`].
    type Mut<'a>
    where
        Self: 'a;

    /// Identify the active variant without borrowing its payload.
    fn tag(&self) -> Self::Tag;
    /// Borrow the active variant for pattern matching.
    fn view(&self) -> Self::Ref<'_>;
    /// Borrow the active variant for in-place mutation.
    fn view_mut(&mut self) -> Self::Mut<'_>;
}

/// A flat value whose entire representation can be read as bytes.
///
/// Native numbers such as `u32` implement this trait. Their byte order and
/// alignment still depend on the target. See [`Wire`] for message formats.
///
/// # Safety
///
/// Every byte in the backing range returned by [`FlatLayout::as_uninit_bytes`]
/// must be initialized, including spare capacity. All valid values, moves and
/// safe mutations must preserve this property. Sized values must have no
/// implicit padding or inactive variant bytes.
pub unsafe trait AsBytes: Flat {
    /// The entire initialized representation, including any spare capacity.
    fn as_bytes(&self) -> &[u8] {
        unsafe { &*Self::ptr_to_bytes(self as *const _ as *mut _) }
    }

    /// # Safety
    ///
    /// Modifications must preserve the validity of `self`.
    unsafe fn as_mut_bytes(&mut self) -> &mut [u8] {
        unsafe { &mut *Self::ptr_to_bytes(self) }
    }

    /// # Safety
    ///
    /// The slice must be correctly aligned and contain a complete, valid
    /// representation of `Self`.
    unsafe fn from_mut_bytes_unchecked(bytes: &mut [u8]) -> &mut Self {
        unsafe { &mut *Self::ptr_from_bytes(bytes) }
    }

    /// Borrow a validated value mutably without losing initialized bytes.
    fn from_mut_bytes(bytes: &mut [u8]) -> Result<&mut Self, Error> {
        Self::validate(bytes)?;
        Ok(unsafe { Self::from_mut_bytes_unchecked(bytes) })
    }

    /// Initialize a value in already initialized storage.
    fn new_in_place_bytes<I: Emplacer<Self>>(bytes: &mut [u8], emplacer: I) -> Result<&mut Self, Error> {
        emplacer.emplace_bytes(bytes)
    }
}

/// A flat type that can be placed at any byte address.
///
/// # Safety
///
/// [`Self::ALIGN`](FlatLayout::ALIGN) must be one on every target.
pub unsafe trait Unaligned: Flat {}

/// A flat type with platform-independent layout and interpretation.
///
/// # Safety
///
/// Size, alignment, field offsets, discriminants and the meaning of the
/// stored bytes must agree across targets, including different byte orders
/// and pointer widths. Padding and unused storage may be uninitialized.
pub unsafe trait Portable: Flat {}

/// A fully initialized, byte-aligned, platform-independent message.
///
/// Implemented automatically for every type with all three guarantees.
pub trait Wire: AsBytes + Unaligned + Portable {
    /// Bytes occupied by this message, excluding trailing spare capacity.
    fn used_bytes(&self) -> &[u8] {
        &self.as_bytes()[..self.size()]
    }

    /// Validate one complete message. Reject any bytes after its occupied part.
    fn from_bytes_exact(bytes: &[u8]) -> Result<&Self, Error> {
        let value = Self::from_bytes(bytes)?;
        let used = value.size();
        if used != bytes.len() {
            return Err(Error {
                kind: crate::error::ErrorKind::InvalidData,
                pos: used,
            });
        }
        Ok(value)
    }

    /// Borrow the first self-delimiting message and return the remaining input.
    ///
    /// The returned message has no spare storage overlapping the remainder.
    /// A zero-length message is rejected so repeated parsing makes progress.
    ///
    /// ```
    /// use flatty_base::traits::Wire;
    /// let (first, rest) = <[u8; 2]>::split_prefix(&[1, 2, 3]).unwrap();
    /// assert_eq!(first, &[1, 2]);
    /// assert_eq!(rest, &[3]);
    /// ```
    fn split_prefix(bytes: &[u8]) -> Result<(&Self, &[u8]), Error> {
        let used = Self::from_bytes(bytes)?.size();
        if used == 0 {
            return Err(Error {
                kind: crate::error::ErrorKind::InvalidData,
                pos: 0,
            });
        }
        let (prefix, rest) = bytes.split_at(used);
        // SAFETY: FlatLayout guarantees that shortening a validated value to
        // its occupied size rounded up to alignment is valid. Wire has alignment one.
        Ok((unsafe { Self::from_bytes_unchecked(prefix) }, rest))
    }
}

impl<T: AsBytes + Unaligned + Portable + ?Sized> Wire for T {}

unsafe impl<T: Flat> FlatLayout for T {
    type AlignAs = Self;
    const MIN_SIZE: usize = size_of::<Self>();

    fn size(&self) -> usize {
        size_of::<Self>()
    }

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        bytes.cast::<Self>()
    }
}

/// Flat types that can be initialized to a default state.
pub trait FlatDefault: Flat {
    type DefaultEmplacer: Emplacer<Self>;

    fn default_emplacer() -> Self::DefaultEmplacer;

    fn default_in_place(bytes: &mut [MaybeUninit<u8>]) -> Result<&mut Self, Error> {
        Self::new_in_place(bytes, Self::default_emplacer())
    }

    /// Initialize a default value in already initialized storage.
    fn default_in_place_bytes(bytes: &mut [u8]) -> Result<&mut Self, Error>
    where
        Self: AsBytes,
    {
        Self::new_in_place_bytes(bytes, Self::default_emplacer())
    }
}

impl<T: Flat + Default> FlatDefault for T {
    type DefaultEmplacer = Self;

    fn default_emplacer() -> Self::DefaultEmplacer {
        Self::default()
    }
}
