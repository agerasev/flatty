use crate::{error::EmptyError, vec::Length};
use core::{
    iter,
    marker::PhantomData,
    mem::{self, size_of, MaybeUninit},
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatDefault, FlatLayout, FlatValidate, Portable, Unaligned},
    utils::floor_mul,
};

/// Growable flat vector of possibly **unsized** items.
///
/// If both `T` and `L` implement [`AsBytes`], all backing bytes must be
/// initialized, including gaps between items and unused capacity.
///
/// # Internal representation
///
/// ```text
///    +-------------+             +-----------+
///    |             v             |           v
/// [next0][data0][next1][data1][next2][data2][0]
///                  |             ^
///                  +-------------+
/// ```
///
/// or
///
/// ```text
///    +-------------+
///    |             v
/// [next0][data0][next1][data1][L::MAX][data2..]
///                  |              ^
///                  +--------------+
/// ```
#[repr(C)]
pub struct FlexVec<T, L = usize>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    _align: [FlexVecAlignAs<T, L>; 0],
    data: [MaybeUninit<u8>],
}

unsafe impl<T, L> Send for FlexVec<T, L>
where
    T: Flat + ?Sized + Send,
    L: Flat + Length + Send,
{
}
unsafe impl<T, L> Sync for FlexVec<T, L>
where
    T: Flat + ?Sized + Sync,
    L: Flat + Length + Sync,
{
}

impl<T, L> FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    const OFFSET_SIZE: usize = size_of::<L>().next_multiple_of(Self::ALIGN);

    pub fn len(&self) -> usize {
        self.iter().count()
    }
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    // SAFETY: data must start at a valid offset slot, or be empty after the last item.
    unsafe fn entry_size(data: &[MaybeUninit<u8>]) -> Option<usize> {
        if data.is_empty() {
            return None;
        }
        let offset = *unsafe { L::from_uninit_bytes_unchecked(data) };
        if offset == L::ZERO {
            None
        } else if offset == L::MAX {
            Some(data.len())
        } else {
            Some(offset.to_usize().unwrap())
        }
    }

    // Locate the terminal zero or the last item, including its offset slot in the used size.
    fn end_from(&self, mut pos: usize) -> (usize, Option<usize>) {
        loop {
            let data = &self.data[pos..];
            // SAFETY: all nonterminal offsets lead to another valid offset slot.
            let offset = *unsafe { L::from_uninit_bytes_unchecked(data) };
            if offset == L::ZERO {
                return (pos, None);
            } else if offset == L::MAX {
                // SAFETY: a maximum offset identifies a valid item occupying the remaining storage.
                let item = unsafe { T::from_uninit_bytes_unchecked(&data[Self::OFFSET_SIZE..]) };
                return (pos, Some(Self::OFFSET_SIZE + item.size().next_multiple_of(Self::ALIGN)));
            }
            pos += offset.to_usize().unwrap();
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &'_ T> {
        let mut data = &self.data[..];
        iter::from_fn(move || {
            // SAFETY: each step splits a valid vector at an entry boundary.
            let len = unsafe { Self::entry_size(data) }?;
            let (entry, rest) = data.split_at(len);
            data = rest;
            Some(unsafe { T::from_uninit_bytes_unchecked(&entry[Self::OFFSET_SIZE..]) })
        })
    }

    fn entries_mut(&mut self) -> impl Iterator<Item = (&mut [MaybeUninit<u8>], &mut T)> {
        let mut data = &mut self.data[..];
        iter::from_fn(move || {
            // SAFETY: the split keeps all yielded items disjoint from subsequent entries.
            let len = unsafe { Self::entry_size(data) }?;
            let (entry, rest) = mem::take(&mut data).split_at_mut(len);
            data = rest;
            let (slot, payload) = entry.split_at_mut(Self::OFFSET_SIZE);
            Some((slot, unsafe { T::from_mut_uninit_bytes_unchecked(payload) }))
        })
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &'_ mut T> {
        self.entries_mut().map(|(_, item)| item)
    }

    fn encode_offset(len: usize, pos: usize) -> Result<L, Error> {
        L::from_usize(len).filter(|offset| *offset != L::MAX).ok_or(Error {
            kind: ErrorKind::LengthOverflow,
            pos,
        })
    }
}

/// Sized type that has same alignment as [`FlexVec<T, L>`](`FlexVec`).
#[repr(C)]
pub struct FlexVecAlignAs<T, L>(T::AlignAs, L)
where
    T: Flat + ?Sized,
    L: Flat + Length;

unsafe impl<T, L> FlatLayout for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    type AlignAs = FlexVecAlignAs<T, L>;
    const MIN_SIZE: usize = Self::OFFSET_SIZE;

    fn size(&self) -> usize {
        let (pos, last) = self.end_from(0);
        pos + last.unwrap_or(Self::OFFSET_SIZE)
    }

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        bytes.cast::<u8>().cast_slice(floor_mul(bytes.len(), Self::ALIGN)) as *mut Self
    }
}

pub struct Empty;
pub struct FromIterator<T, E, I>
where
    T: Flat + ?Sized,
    E: Emplacer<T>,
    I: Iterator<Item = E>,
{
    iter: I,
    _ghost: PhantomData<T>,
}

impl<T, E, I> FromIterator<T, E, I>
where
    T: Flat + ?Sized,
    E: Emplacer<T>,
    I: Iterator<Item = E>,
{
    pub fn new<J: IntoIterator<IntoIter = I>>(into_iter: J) -> Self {
        Self {
            iter: into_iter.into_iter(),
            _ghost: PhantomData,
        }
    }
}

unsafe impl<T, L> Emplacer<FlexVec<T, L>> for Empty
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    fn size_hint(&self) -> Option<usize> {
        Some(FlexVec::<T, L>::MIN_SIZE)
    }

    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlexVec<T, L>, Error> {
        let len = floor_mul(bytes.len(), FlexVec::<T, L>::ALIGN);
        bytes[..len].fill(MaybeUninit::new(0));
        L::ZERO.emplace(bytes)?;
        Ok(unsafe { FlexVec::from_mut_uninit_bytes_unchecked(bytes) })
    }
}

unsafe impl<T, L, E, I> Emplacer<FlexVec<T, L>> for FromIterator<T, E, I>
where
    T: Flat + ?Sized,
    L: Flat + Length,
    E: Emplacer<T>,
    I: Iterator<Item = E>,
{
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlexVec<T, L>, Error> {
        let vec = unsafe { <Empty as Emplacer<FlexVec<T, L>>>::emplace_unchecked(Empty, bytes) }?;
        vec.appender().extend(self.iter)?;
        Ok(vec)
    }
}

impl<T, L> FlatDefault for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    type DefaultEmplacer = Empty;

    fn default_emplacer() -> Empty {
        Empty
    }
}

unsafe impl<T, L> FlatValidate for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        // Validate exactly the part of the input retained by ptr_from_bytes.
        let mut data = &bytes[..floor_mul(bytes.len(), Self::ALIGN)];
        let mut pos = 0;
        loop {
            if data.len() < Self::OFFSET_SIZE {
                return Err(Error {
                    kind: ErrorKind::InsufficientSize,
                    pos,
                });
            }
            let offset = *unsafe { L::from_uninit_bytes(&data[..size_of::<L>()]) }.map_err(|e| e.offset(pos))?;
            if offset == L::ZERO {
                return Ok(());
            }
            let last = offset == L::MAX;
            let len = if last {
                data.len()
            } else {
                offset.to_usize().ok_or(Error {
                    kind: ErrorKind::LengthOverflow,
                    pos,
                })?
            };
            if len > data.len() {
                return Err(Error {
                    kind: ErrorKind::InsufficientSize,
                    pos,
                });
            }
            if len < Self::OFFSET_SIZE || len % Self::ALIGN != 0 {
                return Err(Error {
                    kind: ErrorKind::InvalidData,
                    pos,
                });
            }
            let (entry, rest) = data.split_at(len);
            unsafe { T::validate_uninit(&entry[Self::OFFSET_SIZE..]) }.map_err(|e| e.offset(pos + Self::OFFSET_SIZE))?;
            if last {
                return Ok(());
            }
            data = rest;
            pos += len;
        }
    }
}

unsafe impl<T, L> Flat for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
}

// Empty initializes the whole slice. Writes to AsBytes offsets and payloads
// preserve initialization even on failure, and alignment gaps stay untouched.
unsafe impl<T: AsBytes + ?Sized, L: AsBytes + Length> AsBytes for FlexVec<T, L> {}
unsafe impl<T: Unaligned + ?Sized, L: Unaligned + Length> Unaligned for FlexVec<T, L> {}
unsafe impl<T: Portable + ?Sized, L: Portable + Length> Portable for FlexVec<T, L> {}

impl<T, L> FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    /// Reuse the last known offset when appending several items.
    ///
    /// The first push scans the existing vector. Later pushes only inspect
    /// the previous item, whose size may change through the returned borrow.
    pub fn appender(&mut self) -> Appender<'_, T, L> {
        Appender { vec: self, pos: 0 }
    }

    /// Append an item using the remaining storage.
    ///
    /// This scans the vector. Use [`Self::appender`] for repeated appends.
    /// If emplacement fails the existing items remain valid, but the previous
    /// last item may have given up its unused capacity.
    pub fn push<E: Emplacer<T>>(&mut self, emplacer: E) -> Result<&mut T, Error> {
        self.push_at(&mut 0, emplacer)
    }

    // Leave a valid terminal zero at the next slot, even if emplacement
    // fails or panics. The returned storage starts with that slot.
    fn reserve_entry(&mut self, cursor: &mut usize) -> Result<&mut [MaybeUninit<u8>], Error> {
        let (last_pos, last_len) = self.end_from(*cursor);
        let pos = last_pos + last_len.unwrap_or(0);
        let previous = last_len.map(|len| Self::encode_offset(len, last_pos)).transpose()?;
        if self.data.len() - pos < Self::OFFSET_SIZE + T::MIN_SIZE {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos,
            });
        }
        let (prefix, data) = self.data.split_at_mut(pos);
        if let Some(offset) = previous {
            L::ZERO.emplace(data)?;
            offset.emplace(&mut prefix[last_pos..])?;
        }
        *cursor = pos;
        Ok(data)
    }

    fn push_at<E: Emplacer<T>>(&mut self, cursor: &mut usize, emplacer: E) -> Result<&mut T, Error> {
        let (slot, payload) = self.reserve_entry(cursor)?.split_at_mut(Self::OFFSET_SIZE);
        let item = emplacer.emplace(payload).map_err(|e| e.offset(*cursor + Self::OFFSET_SIZE))?;
        L::MAX.emplace(slot)?;
        Ok(item)
    }

    pub fn push_default(&mut self) -> Result<&mut T, Error>
    where
        T: FlatDefault,
    {
        self.push(T::default_emplacer())
    }

    pub fn clear(&mut self) {
        self.truncate(0);
    }
    pub fn pop(&mut self) -> Result<(), EmptyError> {
        let len = self.len();
        if len > 0 {
            self.truncate(len - 1);
            Ok(())
        } else {
            Err(EmptyError)
        }
    }
    /// Keep at most `len` items. Removed items are left in the unused storage.
    pub fn truncate(&mut self, len: usize) {
        if let Some((slot, _)) = self.entries_mut().nth(len) {
            // Flat items have no drop obligations. Leave their storage untouched and
            // keep it out of the preceding item's (possibly initialized) capacity.
            L::ZERO.emplace(slot).unwrap();
        }
    }
}

/// A cursor for appending to a [`FlexVec`] without rescanning its prefix.
pub struct Appender<'a, T: Flat + ?Sized, L: Flat + Length> {
    vec: &'a mut FlexVec<T, L>,
    pos: usize,
}

impl<T: Flat + ?Sized, L: Flat + Length> Appender<'_, T, L> {
    /// Append an item. On error the cursor can be reused.
    pub fn push(&mut self, emplacer: impl Emplacer<T>) -> Result<&mut T, Error> {
        self.vec.push_at(&mut self.pos, emplacer)
    }

    /// Append a sequence, using size hints to avoid repeatedly initializing
    /// the entire spare capacity for non-final items. The last item receives
    /// all remaining storage. On failure, earlier items remain in the vector.
    ///
    /// An emplacer that underestimates its size can fail with
    /// [`ErrorKind::InsufficientSize`] even when the vector has spare capacity.
    pub fn extend<E: Emplacer<T>>(&mut self, items: impl IntoIterator<Item = E>) -> Result<(), Error> {
        let mut iter = items.into_iter();
        while let Some(item) = iter.next() {
            if iter.size_hint().0 == 0 {
                self.push(item)?;
                continue;
            }

            let slot_size = FlexVec::<T, L>::OFFSET_SIZE;
            let (slot, payload) = self.vec.reserve_entry(&mut self.pos)?.split_at_mut(slot_size);
            let len = payload.len();
            let limit = item
                .size_hint()
                .and_then(|n| n.checked_next_multiple_of(FlexVec::<T, L>::ALIGN))
                .filter(|&n| n >= T::MIN_SIZE && len.saturating_sub(n) >= slot_size)
                .filter(|&n| FlexVec::<T, L>::encode_offset(slot_size + n, self.pos).is_ok())
                .unwrap_or(len);
            let value = item
                .emplace(&mut payload[..limit])
                .map_err(|e| e.offset(self.pos + slot_size))?;
            if limit == len {
                L::MAX.emplace(slot)?;
                continue;
            }

            // Commit the actual size even if the hint was an overestimate.
            // A finite offset followed by zero keeps uninitialized storage
            // outside the item's metadata until the next successful append.
            let used = value.size().next_multiple_of(FlexVec::<T, L>::ALIGN);
            let span = slot_size + used;
            let offset = FlexVec::<T, L>::encode_offset(span, self.pos)?;
            L::ZERO.emplace(&mut payload[used..])?;
            offset.emplace(slot)?;
            self.pos += span;
        }
        Ok(())
    }

    /// Append a default item.
    pub fn push_default(&mut self) -> Result<&mut T, Error>
    where
        T: FlatDefault,
    {
        self.push(T::default_emplacer())
    }
}

/// Creates a [`FlexVec`] emplacer from a list of emplacers.
///
/// ```
/// use flatty_base::traits::AsBytes;
/// use flatty_containers::flex::{flex_vec, FlexVec};
/// let mut bytes = [0; 8];
/// let values = FlexVec::<u8, u8>::new_in_place_bytes(&mut bytes, flex_vec![1, 2]).unwrap();
/// assert_eq!(values.len(), 2);
/// ```
#[macro_export]
macro_rules! flex_vec {
    () => {
        $crate::flex::Empty
    };
    ($($x:expr),+ $(,)?) => {
        $crate::flex::FromIterator::new([$($x),+])
    };
}
pub use flex_vec;

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::{bytes::Aligned, vec::FlatVec};
    use core::mem::{align_of_val, size_of_val};

    #[test]
    fn size_hints_include_length_and_final_alignment() {
        fn hint<T: Flat + ?Sized>(init: impl Emplacer<T>) -> Option<usize> {
            init.size_hint()
        }
        type V = FlatVec<[u8; 3], u32>;
        assert_eq!(hint::<V>(crate::flat_vec![[1; 3]]), Some(8));
        let iter = [[1; 3]; 3].into_iter();
        assert_eq!(hint::<V>(crate::vec::FromIterator(iter.clone())), Some(16));
        assert_eq!(hint::<V>(crate::vec::FromIterator(iter.filter(|_| true))), None);
        assert_eq!(hint::<crate::string::FlatString<u32>>(crate::string::FromStr("abc")), Some(8));
    }

    #[test]
    fn bulk_emplacement_keeps_last_items_capacity() {
        type Items = FlexVec<FlatVec<u8, u8>, u8>;
        let mut bytes = [MaybeUninit::uninit(); 12];
        let init = flex_vec![crate::flat_vec![1], crate::flat_vec![2]];
        let items = Items::new_in_place(&mut bytes, init).unwrap();
        assert_eq!(items.as_bytes(), &[3, 1, 1, u8::MAX, 1, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(items.iter().next().unwrap().capacity(), 1);
        let last = items.iter_mut().last().unwrap();
        assert_eq!(last.capacity(), 7);
        last.push(3).unwrap();
        Items::validate(items.as_bytes()).unwrap();
    }

    #[test]
    fn inaccurate_hints_keep_the_cursor_and_prefix_valid() {
        type Item = FlatVec<u8, u8>;
        type Items = FlexVec<Item, u8>;
        struct Hinted(usize, u8);
        // SAFETY: All writes are delegated to the checked array initializer.
        unsafe impl Emplacer<Item> for Hinted {
            fn size_hint(&self) -> Option<usize> {
                Some(self.0)
            }
            unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut Item, Error> {
                crate::flat_vec![self.1].emplace(bytes)
            }
        }

        let mut bytes = [0; 12];
        let items = Items::default_in_place_bytes(&mut bytes).unwrap();
        let mut append = items.appender();
        let err = append.extend([Hinted(7, 1), Hinted(1, 2), Hinted(2, 3)]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InsufficientSize);
        assert_eq!(err.pos, 4);
        append.extend([Hinted(usize::MAX, 4), Hinted(0, 5)]).unwrap();
        assert_eq!(&items.as_bytes()[..9], &[3, 1, 1, 3, 1, 4, u8::MAX, 1, 5]);
        Items::validate(items.as_bytes()).unwrap();
    }

    #[test]
    fn a_reserved_or_oversized_offset_cannot_be_fixed_by_growing_storage() {
        type Items = FlexVec<FlatVec<u8, u8>, u8>;
        for count in [253, 254] {
            let mut storage = [0u8; 300];
            let items = Items::default_in_place_bytes(&mut storage).unwrap();
            items.push(crate::vec::FromIterator((0..count).map(|_| 1))).unwrap();
            let err = items.push_default().unwrap_err();
            assert_eq!(
                err,
                Error {
                    kind: ErrorKind::LengthOverflow,
                    pos: 0
                }
            );
            Items::validate(items.as_bytes()).unwrap();
            assert_eq!(items.iter().next().unwrap().len(), count);
        }
    }

    #[test]
    fn cursor_tracks_mutated_items_and_recovers_after_failure() {
        type Items = FlexVec<FlatVec<u8, u8>, u8>;
        let mut bytes = [0; 9];
        let items = Items::new_in_place_bytes(&mut bytes, flex_vec![]).unwrap();
        items.push(crate::flat_vec![1]).unwrap();
        let mut append = items.appender();
        append.push_default().unwrap().push_slice(&[2, 3]).unwrap();
        assert!(append.push(crate::flat_vec![4]).is_err());
        append.push_default().unwrap();
        assert_eq!(items.size(), 9);
        let mut iter = items.iter();
        assert_eq!(iter.next().unwrap().as_slice(), [1]);
        assert_eq!(iter.next().unwrap().as_slice(), [2, 3]);
        assert!(iter.next().unwrap().is_empty());
        assert!(iter.next().is_none());
        Items::validate(items.as_bytes()).unwrap();
    }

    #[test]
    fn padded_items() {
        #[repr(C)]
        struct Item(u8, u32);
        unsafe impl FlatValidate for Item {
            unsafe fn validate_unchecked(_: &[MaybeUninit<u8>]) -> Result<(), Error> {
                Ok(())
            }
        }
        unsafe impl Flat for Item {}

        type Items = FlexVec<Item, u8>;
        let mut bytes = Aligned::new(32, 4);
        let init = FromIterator::new([Item(1, 2), Item(3, 4)]);
        let items = Items::new_in_place(&mut bytes, init).unwrap();
        *items.iter_mut().next().unwrap() = Item(5, 6);
        assert_eq!(items.size(), 24);
        let items = unsafe { Items::from_uninit_bytes(items.as_uninit_bytes()) }.unwrap();
        assert_eq!(items.iter().map(|item| item.1).sum::<u32>(), 10);
    }

    #[test]
    fn initialized_spare_capacity() {
        type Items = FlexVec<u8, u8>;
        let mut bytes = [MaybeUninit::uninit(); 8];
        let items = Items::default_in_place(&mut bytes).unwrap();
        assert_eq!(items.as_bytes(), &[0; 8]);
        items.push(1).unwrap();
        items.push(2).unwrap();
        assert_eq!(items.as_bytes(), &[2, 1, u8::MAX, 2, 0, 0, 0, 0]);
        items.truncate(1);
        assert_eq!(items.size(), 3);
        assert_eq!(items.iter().copied().next(), Some(1));
        Items::validate(items.as_bytes()).unwrap();
        items.pop().unwrap();
        assert!(items.is_empty());
        assert!(items.as_bytes().iter().all(|&b| b <= 2));
    }

    #[test]
    fn aligned_nested_items() {
        type Items = FlexVec<FlatVec<u8, u8>, u32>;
        let mut bytes = Aligned::new(20, 4);
        let items = Items::default_in_place(&mut bytes).unwrap();
        items.push(crate::flat_vec![3]).unwrap();
        items.push(crate::flat_vec![4]).unwrap();
        let entry = 4 + 2usize.next_multiple_of(Items::ALIGN);
        assert_eq!(items.size(), 2 * entry);
        assert_eq!(&items.as_bytes()[4..6], &[1, 3]);
        assert!(items.as_bytes()[6..entry].iter().all(|&b| b == 0));
        assert_eq!(&items.as_bytes()[entry + 4..entry + 6], &[1, 4]);
        assert!(items.as_bytes()[entry + 6..].iter().all(|&b| b == 0));
        Items::validate(items.as_bytes()).unwrap();
    }

    #[test]
    fn failed_push_keeps_valid_prefix() {
        type Items = FlexVec<FlatVec<u8, u8>, u8>;
        let mut bytes = [MaybeUninit::uninit(); 6];
        let items = Items::default_in_place(&mut bytes).unwrap();
        items.push(crate::flat_vec![1]).unwrap();
        assert!(items.push(crate::flat_vec![2, 3]).is_err());
        assert_eq!(items.len(), 1);
        assert_eq!(items.iter().next().unwrap().as_slice(), &[1]);
        Items::validate(items.as_bytes()).unwrap();
        items.push(crate::flat_vec![2]).unwrap();
        assert_eq!(items.size(), 6);
        assert!(items.push_default().is_err());
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn invalid_offsets_and_short_payloads() {
        type Items = FlexVec<FlatVec<u8, u8>, u8>;
        assert!(Items::validate(&[10, 0]).is_err());
        assert!(Items::validate(&[2, 0]).is_err());
        // The first vector claims two elements but only one precedes the next offset.
        assert!(Items::validate(&[3, 2, 7, u8::MAX, 1, 8]).is_err());
    }

    #[test]
    fn align() {
        let mut bytes = Aligned::new(10, 4);
        let flex_vec = FlexVec::<FlatVec<i32, u16>, u16>::default_in_place(&mut bytes).unwrap();
        assert_eq!(FlexVec::<FlatVec<i32, u16>, u16>::OFFSET_SIZE, 4);

        assert_eq!(align_of_val(flex_vec), 4);
        assert_eq!(size_of_val(flex_vec), 8);
        assert_eq!(flex_vec.size(), 4);
    }

    #[test]
    fn push() {
        let mut bytes = Aligned::new((4 + 4) * 3 + 4 * 3, 4);
        let flex_vec = FlexVec::<FlatVec<i32, u16>, u16>::default_in_place(&mut bytes).unwrap();
        assert_eq!(FlexVec::<FlatVec<i32, u16>, u16>::OFFSET_SIZE, flex_vec.size());

        flex_vec.push_default().unwrap().push_slice(&[0, 1]).unwrap();
        flex_vec.push_default().unwrap();
        flex_vec.push_default().unwrap().push_slice(&[2]).unwrap();

        assert_eq!(flex_vec.len(), 3);
        assert_eq!(flex_vec.iter().next().unwrap().as_slice(), [0, 1].as_slice());
        assert_eq!(flex_vec.iter().nth(1).unwrap().as_slice(), [].as_slice());
        assert_eq!(flex_vec.iter().nth(2).unwrap().as_slice(), [2].as_slice());
        assert!(flex_vec.iter().nth(3).is_none());
    }

    #[test]
    fn push_modify() {
        let mut bytes = Aligned::new((4 + 4) * 3 + 4 * 3, 4);
        let flex_vec = FlexVec::<FlatVec<i32, u16>, u16>::default_in_place(&mut bytes).unwrap();
        assert_eq!(FlexVec::<FlatVec<i32, u16>, u16>::OFFSET_SIZE, flex_vec.size());

        flex_vec.push_default().unwrap().push_slice(&[0, 1]).unwrap();
        flex_vec.push_default().unwrap().push_slice(&[2]).unwrap();

        assert_eq!(flex_vec.iter_mut().next().unwrap().pop(), Some(1));

        assert_eq!(flex_vec.len(), 2);
        assert_eq!(flex_vec.iter().next().unwrap().as_slice(), [0].as_slice());
        assert_eq!(flex_vec.iter().nth(1).unwrap().as_slice(), [2].as_slice());
        assert!(flex_vec.iter().nth(2).is_none());
    }
}
