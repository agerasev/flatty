use core::{
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
    ptr,
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatBase, FlatDefault, FlatSized, FlatUnsized, FlatValidate, Portable, Unaligned},
    utils::{ceil_mul, floor_mul, max, mem::slice_ptr_len},
};
use stavec::GenericVec;

pub use stavec::traits::{Length, Slot};

/// A spare slot may have an invalid bit pattern for `T`. When `T: AsBytes`,
/// all its bytes must still be initialized.
#[repr(transparent)]
pub struct MaybeInvalid<T: FlatSized>(MaybeUninit<T>);
unsafe impl<T: FlatSized> Slot for MaybeInvalid<T> {
    type Item = T;

    fn new(item: Self::Item) -> Self {
        Self(MaybeUninit::new(item))
    }
    unsafe fn assume_init(self) -> Self::Item {
        self.0.assume_init()
    }
    unsafe fn assume_init_read(&self) -> Self::Item {
        self.0.assume_init_read()
    }
}

/// Growable flat vector of sized items.
///
/// It doesn't allocate memory on the heap but instead stores its contents in the same memory behind itself.
///
/// If `T: AsBytes`, all slots (including unused capacity) must have
/// initialized bytes regardless of `L`. Mutable access to spare slots permits
/// swapping them between vectors with different length types.
/// If both `L` and `T` implement [`AsBytes`], any alignment gaps before
/// or after the slots must also be initialized.
#[repr(transparent)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct FlatVec<T, L = usize>(GenericVec<[MaybeInvalid<T>], L>)
where
    T: Flat + Sized,
    L: Flat + Length;

impl<T, L> Deref for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    type Target = GenericVec<[MaybeInvalid<T>], L>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<T, L> DerefMut for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

trait DataOffset<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    const DATA_OFFSET: usize = ceil_mul(L::SIZE, T::ALIGN);

    fn slots(len: usize) -> usize {
        floor_mul(len - Self::DATA_OFFSET, max(T::ALIGN, L::ALIGN))
            .checked_div(T::SIZE)
            .unwrap_or(0)
    }
}

impl<T, L> DataOffset<T, L> for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
}

/// Sized type that has same alignment as [`FlatVec<T, L>`](`FlatVec`).
#[repr(C)]
pub struct FlatVecAlignAs<T, L>(T, L)
where
    T: Flat + Sized,
    L: Flat + Length;

unsafe impl<T, L> FlatBase for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    const ALIGN: usize = max(L::ALIGN, T::ALIGN);
    const MIN_SIZE: usize = Self::DATA_OFFSET;

    fn size(&self) -> usize {
        Self::DATA_OFFSET + T::SIZE * self.len()
    }
}

unsafe impl<T, L> FlatUnsized for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    type AlignAs = FlatVecAlignAs<T, L>;

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        let meta = Self::slots(slice_ptr_len(bytes));
        ptr::slice_from_raw_parts_mut(bytes as *mut u8, meta) as *mut Self
    }
    unsafe fn ptr_to_bytes(this: *mut Self) -> *mut [u8] {
        let len = Self::DATA_OFFSET + slice_ptr_len(this as *mut [T]) * T::SIZE;
        ptr::slice_from_raw_parts_mut(this as *mut u8, ceil_mul(len, Self::ALIGN))
    }
}

pub struct Empty;
pub struct FromArray<T, const N: usize>(pub [T; N]);
pub struct FromIterator<T, I: Iterator<Item = T>>(pub I);

unsafe impl<T, L> Emplacer<FlatVec<T, L>> for Empty
where
    T: Flat + Sized,
    L: Flat + Length,
{
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatVec<T, L>, Error> {
        // Include the gap after the length, all spare slots and any tail padding.
        bytes[L::SIZE..].fill(MaybeUninit::new(0));
        unsafe { (bytes.as_mut_ptr() as *mut L).write(L::zero()) };
        // Now it's safe to assume that `Self` is initialized, because vector data is `[MaybeInvalid<T>]`.
        Ok(unsafe { FlatVec::from_mut_uninit_bytes_unchecked(bytes) })
    }
}

unsafe impl<T, L, const N: usize> Emplacer<FlatVec<T, L>> for FromArray<T, N>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatVec<T, L>, Error> {
        let vec = unsafe { <Empty as Emplacer<FlatVec<T, L>>>::emplace_unchecked(Empty, bytes) }?;
        if vec.capacity() < N {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos: 0,
            });
        }
        vec.extend_until_full(self.0);
        Ok(vec)
    }
}

unsafe impl<T, L, I: Iterator<Item = T>> Emplacer<FlatVec<T, L>> for FromIterator<T, I>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatVec<T, L>, Error> {
        let vec = unsafe { <Empty as Emplacer<FlatVec<T, L>>>::emplace_unchecked(Empty, bytes) }?;
        for x in self.0 {
            if vec.push(x).is_err() {
                return Err(Error {
                    kind: ErrorKind::InsufficientSize,
                    pos: 0,
                });
            }
        }
        Ok(vec)
    }
}

impl<T, L> FlatDefault for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    type DefaultEmplacer = Empty;

    fn default_emplacer() -> Empty {
        Empty
    }
}

unsafe impl<T, L> FlatValidate for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        unsafe { L::validate_unchecked(bytes) }?;
        let len = unsafe { L::from_uninit_bytes_unchecked(bytes) }.to_usize();
        let data = &bytes[Self::DATA_OFFSET..];
        let capacity = Self::slots(bytes.len());
        let Some(len) = len.filter(|&len| len <= capacity) else {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos: Self::DATA_OFFSET,
            });
        };
        for i in 0..len {
            let start = i * T::SIZE;
            unsafe { T::validate_unchecked(&data[start..start + T::SIZE]) }
                .map_err(|e| e.offset(Self::DATA_OFFSET + start))?;
        }
        Ok(())
    }
}

unsafe impl<T, L> Flat for FlatVec<T, L>
where
    T: Flat + Sized,
    L: Flat + Length,
{
}

// The vector is unsized and cannot be moved by value. Typed writes replace
// only the length or slots, preserving the initialized gaps between them.
unsafe impl<T: AsBytes, L: AsBytes + Length> AsBytes for FlatVec<T, L> {}
unsafe impl<T: Unaligned, L: Unaligned + Length> Unaligned for FlatVec<T, L> {}
unsafe impl<T: Portable, L: Portable + Length> Portable for FlatVec<T, L> {}

/// Creates [`FlatVec`] emplacer from given array.
#[macro_export]
macro_rules! flat_vec {
    () => {
        $crate::vec::FromArray([])
    };
    ($elem:expr; $n:expr) => {
        $crate::vec::FromArray([$elem; $n])
    };
    ($($x:expr),+ $(,)?) => {
        $crate::vec::FromArray([$($x),+])
    };
}
pub use flat_vec;

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::bytes::AlignedBytes;
    use std::mem::{align_of_val, size_of_val, swap};

    #[test]
    fn initialized_gaps_and_transferable_slots() {
        const OFFSET: usize = FlatVec::<u32, u8>::DATA_OFFSET;
        let mut a = AlignedBytes::new(12, 4);
        let mut b = AlignedBytes::new(8, 4);
        let a = FlatVec::<u32, u8>::default_in_place(&mut a).unwrap();
        let b = FlatVec::<u32, u16>::default_in_place(&mut b).unwrap();
        a.push(1).unwrap();
        swap(&mut a.free_space_as_mut_slice()[0], &mut b.free_space_as_mut_slice()[0]);
        assert_eq!(a.as_bytes()[0], 1);
        assert_eq!(&a.as_bytes()[1..OFFSET], &[0; OFFSET - 1]);
        assert_eq!(&a.as_bytes()[OFFSET + 4..], &[0; 4]);
        assert!(b.as_bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn initialized_tail_padding() {
        let mut bytes = AlignedBytes::new(8, 4);
        let vec = FlatVec::<[u8; 3], u32>::new_in_place(&mut bytes, flat_vec![[1, 2, 3]]).unwrap();
        vec[0] = [4, 5, 6];
        assert_eq!(vec.as_bytes().len(), size_of_val(vec));
        assert_eq!(&vec.as_bytes()[4..7], &[4, 5, 6]);
        assert!(vec.as_bytes()[7..].iter().all(|&b| b == 0));
        assert_eq!(FlatVec::<[u8; 3], u32>::from_bytes(vec.as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn data_offset() {
        let mut bytes = AlignedBytes::new(4 + 3 * 4, 4);
        let flat_vec = FlatVec::<i32, u16>::default_in_place(&mut bytes).unwrap();

        assert_eq!(align_of_val(flat_vec), FlatVec::<i32, u16>::ALIGN);
    }

    #[test]
    fn align() {
        let mut bytes = AlignedBytes::new(4 + 3 * 2, 4);
        let flat_vec = FlatVec::<i16, u32>::default_in_place(&mut bytes).unwrap();

        assert_eq!(align_of_val(flat_vec), 4);
        assert_eq!(flat_vec.capacity(), 2);
        assert_eq!(size_of_val(flat_vec), 8);
    }

    #[test]
    fn len_cap() {
        let mut bytes = AlignedBytes::new(4 + 3 * 4, 4);
        let flat_vec = FlatVec::<i32, u32>::default_in_place(&mut bytes).unwrap();
        assert_eq!(flat_vec.capacity(), 3);
        assert_eq!(flat_vec.len(), 0);
    }

    #[test]
    fn size() {
        let mut bytes = AlignedBytes::new(4 + 3 * 4, 4);
        let flat_vec = FlatVec::<i32, u32>::default_in_place(&mut bytes).unwrap();
        assert_eq!(FlatVec::<i32, u32>::DATA_OFFSET, flat_vec.size());

        for i in 0.. {
            if flat_vec.push(i).is_err() {
                break;
            }
        }
        assert_eq!(flat_vec.len(), 3);
        assert_eq!(size_of_val(flat_vec), flat_vec.size());
    }

    #[test]
    fn push_slice() {
        let mut bytes = AlignedBytes::new(4 * 6, 4);
        let vec = FlatVec::<i32, u32>::default_in_place(&mut bytes).unwrap();
        assert_eq!(vec.capacity(), 5);
        assert_eq!(vec.len(), 0);
        assert_eq!(vec.remaining(), 5);

        vec.push_slice(&[1, 2]).unwrap();
        assert_eq!(vec.len(), 2);
        assert_eq!(vec.remaining(), 3);
        assert_eq!(vec.as_slice(), &[1, 2][..]);

        vec.push_slice(&[3, 4]).unwrap();
        assert_eq!(vec.len(), 4);
        assert_eq!(vec.remaining(), 1);
        assert_eq!(vec.as_slice(), &[1, 2, 3, 4][..]);

        assert!(vec.push_slice(&[5, 6]).is_err());
        assert_eq!(vec.len(), 4);

        vec.push_slice(&[5]).unwrap();
        assert_eq!(vec.len(), 5);
        assert_eq!(vec.remaining(), 0);
        assert_eq!(vec.as_slice(), &[1, 2, 3, 4, 5][..]);
    }

    #[test]
    fn eq() {
        let mut mem_a = AlignedBytes::new(4 * 5, 4);
        let vec_a = FlatVec::<i32, u32>::new_in_place(&mut mem_a, flat_vec![1, 2, 3, 4]).unwrap();

        let mut mem_b = AlignedBytes::new(4 * 5, 4);
        let vec_b = FlatVec::<i32, u32>::new_in_place(&mut mem_b, flat_vec![1, 2, 3, 4]).unwrap();

        let mut mem_c = AlignedBytes::new(4 * 3, 4);
        let vec_c = FlatVec::<i32, u32>::new_in_place(&mut mem_c, flat_vec![1, 2]).unwrap();

        assert_eq!(vec_a, vec_b);
        assert_ne!(vec_a, vec_c);
        assert_ne!(vec_b, vec_c);

        vec_b[3] = 5;
        assert_ne!(vec_a, vec_b);
    }
}
