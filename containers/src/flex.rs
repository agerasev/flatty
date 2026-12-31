use crate::{error::EmptyError, vec::Length};
use core::{
    iter,
    marker::PhantomData,
    mem::{self, MaybeUninit},
    ptr,
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatBase, FlatDefault, FlatSized, FlatUnsized, FlatValidate, Portable, Unaligned},
    utils::{ceil_mul, floor_mul, max, mem::slice_ptr_len},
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
    const OFFSET_SIZE: usize = ceil_mul(max(L::SIZE, 1), Self::ALIGN);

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
        if offset == L::zero() {
            None
        } else if offset == L::max_value() {
            Some(data.len())
        } else {
            Some(offset.to_usize().unwrap())
        }
    }

    // Locate the terminal zero or the last item, including its offset slot in the used size.
    fn end(&self) -> (usize, Option<usize>) {
        let mut pos = 0;
        loop {
            let data = &self.data[pos..];
            // SAFETY: all nonterminal offsets lead to another valid offset slot.
            let offset = *unsafe { L::from_uninit_bytes_unchecked(data) };
            if offset == L::zero() {
                return (pos, None);
            } else if offset == L::max_value() {
                // SAFETY: a maximum offset identifies a valid item occupying the remaining storage.
                let item = unsafe { T::from_uninit_bytes_unchecked(&data[Self::OFFSET_SIZE..]) };
                return (pos, Some(Self::OFFSET_SIZE + ceil_mul(item.size(), Self::ALIGN)));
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
        L::from_usize(len).filter(|offset| *offset < L::max_value()).ok_or(Error {
            kind: ErrorKind::InsufficientSize,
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

unsafe impl<T, L> FlatBase for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    const ALIGN: usize = max(L::ALIGN, T::ALIGN);
    const MIN_SIZE: usize = Self::OFFSET_SIZE;

    fn size(&self) -> usize {
        let (pos, last) = self.end();
        pos + last.unwrap_or(Self::OFFSET_SIZE)
    }
}

unsafe impl<T, L> FlatUnsized for FlexVec<T, L>
where
    T: Flat + ?Sized,
    L: Flat + Length,
{
    type AlignAs = FlexVecAlignAs<T, L>;

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        ptr::slice_from_raw_parts_mut(bytes as *mut u8, floor_mul(slice_ptr_len(bytes), Self::ALIGN)) as *mut Self
    }
    unsafe fn ptr_to_bytes(this: *mut Self) -> *mut [u8] {
        ptr::slice_from_raw_parts_mut(this as *mut u8, slice_ptr_len(this as *mut [u8]))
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
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlexVec<T, L>, Error> {
        let len = floor_mul(bytes.len(), FlexVec::<T, L>::ALIGN);
        bytes[..len].fill(MaybeUninit::new(0));
        L::zero().emplace(bytes)?;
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
        let mut data = &mut vec.data[..];
        let mut pos = 0;
        let mut iter = self.iter.peekable();
        while let Some(emplacer) = iter.next() {
            let header = FlexVec::<T, L>::OFFSET_SIZE;
            if data.len() < header {
                return Err(Error {
                    kind: ErrorKind::InsufficientSize,
                    pos,
                });
            }
            let (slot, payload) = data.split_at_mut(header);
            let item = emplacer.emplace(payload).map_err(|e| e.offset(pos + header))?;
            if iter.peek().is_none() {
                L::max_value().emplace(slot)?;
                break;
            }
            let len = ceil_mul(item.size(), FlexVec::<T, L>::ALIGN);
            let offset = header + len;
            FlexVec::<T, L>::encode_offset(offset, pos)?.emplace(slot)?;
            data = &mut payload[len..];
            pos += offset;
        }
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
            let offset = *unsafe { L::from_uninit_bytes(&data[..L::SIZE]) }.map_err(|e| e.offset(pos))?;
            if offset == L::zero() {
                return Ok(());
            }
            let last = offset == L::max_value();
            let len = if last {
                data.len()
            } else {
                offset.to_usize().ok_or(Error {
                    kind: ErrorKind::InvalidData,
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
    /// Append an item using the remaining storage.
    ///
    /// If emplacement fails the existing items remain valid, but the previous
    /// last item may have given up its unused capacity.
    pub fn push<E: Emplacer<T>>(&mut self, emplacer: E) -> Result<&mut T, Error> {
        let (last_pos, last_len) = self.end();
        let pos = last_pos + last_len.unwrap_or(0);
        if self.data.len() - pos < Self::OFFSET_SIZE + T::MIN_SIZE {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos,
            });
        }
        let (prefix, data) = self.data.split_at_mut(pos);
        let (slot, payload) = data.split_at_mut(Self::OFFSET_SIZE);
        if let Some(len) = last_len {
            let offset = Self::encode_offset(len, last_pos)?;
            // First terminate the existing vector. A failed or panicking emplacer may
            // leave arbitrary bytes in the new payload, so it must be unreachable.
            L::zero().emplace(slot)?;
            offset.emplace(&mut prefix[last_pos..])?;
        }
        let item = emplacer.emplace(payload).map_err(|e| e.offset(pos + Self::OFFSET_SIZE))?;
        L::max_value().emplace(slot)?;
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
            L::zero().emplace(slot).unwrap();
        }
    }
}

/// Creates [`FlexVec`] emplacer from given array of emplacers.
#[macro_export]
macro_rules! flex_vec {
    () => {
        $crate::flex::FromIter([])
    };
    ($($x:expr),+ $(,)?) => {
        $crate::flex::FromIter([$($x),+])
    };
}
pub use flex_vec;

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::{bytes::AlignedBytes, vec::FlatVec};
    use core::mem::{align_of_val, size_of_val};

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
        let mut bytes = AlignedBytes::new(32, 4);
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
        let mut bytes = AlignedBytes::new(20, 4);
        let items = Items::default_in_place(&mut bytes).unwrap();
        items.push(crate::flat_vec![3]).unwrap();
        items.push(crate::flat_vec![4]).unwrap();
        let entry = 4 + ceil_mul(2, Items::ALIGN);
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
        let mut bytes = AlignedBytes::new(10, 4);
        let flex_vec = FlexVec::<FlatVec<i32, u16>, u16>::default_in_place(&mut bytes).unwrap();
        assert_eq!(FlexVec::<FlatVec<i32, u16>, u16>::OFFSET_SIZE, 4);

        assert_eq!(align_of_val(flex_vec), 4);
        assert_eq!(size_of_val(flex_vec), 8);
        assert_eq!(flex_vec.size(), 4);
    }

    #[test]
    fn push() {
        let mut bytes = AlignedBytes::new((4 + 4) * 3 + 4 * 3, 4);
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
        let mut bytes = AlignedBytes::new((4 + 4) * 3 + 4 * 3, 4);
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
