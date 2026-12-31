use core::{
    fmt::{self, Display, Formatter, Write},
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
    ptr,
    str::from_utf8,
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatBase, FlatDefault, FlatSized, FlatUnsized, FlatValidate, Portable, Unaligned},
    utils::{floor_mul, mem::slice_ptr_len},
};
use stavec::GenericString;

pub use stavec::traits::{Length, Slot};

/// Growable flat UTF-8 string.
///
/// It doesn't allocate memory on the heap but instead stores its contents in the same memory behind itself.
///
/// Its backing slice, including unused capacity, must always be initialized.
#[repr(transparent)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct FlatString<L: Flat + Length = usize>(GenericString<[u8], L>);

impl<L: Flat + Length> Deref for FlatString<L> {
    type Target = GenericString<[u8], L>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<L: Flat + Length> DerefMut for FlatString<L> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

trait DataOffset<L: Flat + Length> {
    const DATA_OFFSET: usize = L::SIZE;
}

impl<L: Flat + Length> DataOffset<L> for FlatString<L> {}

unsafe impl<L: Flat + Length> FlatBase for FlatString<L> {
    const ALIGN: usize = L::ALIGN;
    const MIN_SIZE: usize = Self::DATA_OFFSET;

    fn size(&self) -> usize {
        Self::DATA_OFFSET + self.len()
    }
}

unsafe impl<L: Flat + Length> FlatUnsized for FlatString<L> {
    type AlignAs = L;

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        let meta = floor_mul(slice_ptr_len(bytes) - Self::DATA_OFFSET, Self::ALIGN);
        ptr::slice_from_raw_parts_mut(bytes as *mut u8, meta) as *mut Self
    }
    unsafe fn ptr_to_bytes(this: *mut Self) -> *mut [u8] {
        let len = Self::DATA_OFFSET + slice_ptr_len(this as *mut [u8]);
        ptr::slice_from_raw_parts_mut(this as *mut u8, len)
    }
}

pub struct Empty;
pub struct FromStr<S: AsRef<str>>(pub S);

unsafe impl<L: Flat + Length> Emplacer<FlatString<L>> for Empty {
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatString<L>, Error> {
        // The entire tail, including spare capacity, is stored as [u8].
        bytes[L::SIZE..].fill(MaybeUninit::new(0));
        unsafe { (bytes.as_mut_ptr() as *mut L).write(L::zero()) };
        Ok(unsafe { FlatString::from_mut_uninit_bytes_unchecked(bytes) })
    }
}

unsafe impl<L: Flat + Length, S: AsRef<str>> Emplacer<FlatString<L>> for FromStr<S> {
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatString<L>, Error> {
        let vec = unsafe { <Empty as Emplacer<FlatString<L>>>::emplace_unchecked(Empty, bytes) }?;
        vec.push_str(self.0.as_ref()).map_err(|_| Error {
            kind: ErrorKind::InsufficientSize,
            pos: 0,
        })?;
        Ok(vec)
    }
}

impl<L: Flat + Length> FlatDefault for FlatString<L> {
    type DefaultEmplacer = Empty;

    fn default_emplacer() -> Empty {
        Empty
    }
}

unsafe impl<L: Flat + Length> FlatValidate for FlatString<L> {
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        unsafe { L::validate_unchecked(bytes) }?;
        let len = unsafe { L::from_uninit_bytes_unchecked(bytes) }.to_usize();
        let data = &bytes[Self::DATA_OFFSET..];
        let Some(len) = len.filter(|&len| len <= floor_mul(data.len(), Self::ALIGN)) else {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos: Self::DATA_OFFSET,
            });
        };
        // Only the occupied UTF-8 bytes need to be inspected.
        let text = unsafe { core::slice::from_raw_parts(data.as_ptr().cast(), len) };
        match from_utf8(text) {
            Ok(_) => Ok(()),
            Err(e) => Err(Error {
                kind: ErrorKind::InvalidData,
                pos: Self::DATA_OFFSET + e.valid_up_to(),
            }),
        }
    }
}

unsafe impl<L: Flat + Length> Flat for FlatString<L> {}
// The byte tail begins immediately after L. Its capacity is rounded down to
// a multiple of L's alignment, so the backing range contains no tail padding.
unsafe impl<L: AsBytes + Length> AsBytes for FlatString<L> {}
unsafe impl<L: Unaligned + Length> Unaligned for FlatString<L> {}
unsafe impl<L: Portable + Length> Portable for FlatString<L> {}

impl<L: Flat + Length> Write for FlatString<L> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.push_str(s).map_err(|_| Default::default())
    }
    fn write_char(&mut self, c: char) -> core::fmt::Result {
        self.push(c).map_err(|_| Default::default())
    }
}

impl<L: Flat + Length> Display for FlatString<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

/// Creates [`FlatString`] emplacer from given array.
#[macro_export]
macro_rules! flat_string {
    () => {
        $crate::string::FromStr("")
    };
    ($s:literal) => {
        $crate::string::FromStr($s)
    };
}
pub use flat_string;

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::bytes::AlignedBytes;

    #[test]
    fn push_str() {
        let mut bytes = AlignedBytes::new(4 + 8, 4);
        let string = FlatString::<u32>::default_in_place(&mut bytes).unwrap();
        assert_eq!(string.capacity(), 8);
        assert_eq!(string.len(), 0);
        assert_eq!(string.remaining(), 8);

        string.push_str("abc").unwrap();
        assert_eq!(string.len(), 3);
        assert_eq!(string.remaining(), 5);
        assert_eq!(string.as_str(), "abc");
        assert_eq!(&string.as_bytes()[..4], &3u32.to_ne_bytes());
        assert_eq!(&string.as_bytes()[4..], b"abc\0\0\0\0\0");

        string.push_str("defgh").unwrap();
        assert_eq!(string.len(), 8);
        assert_eq!(string.remaining(), 0);
        assert_eq!(string.as_str(), "abcdefgh");

        assert!(string.push_str("i").is_err());
    }

    #[test]
    fn eq() {
        let mut mem_a = AlignedBytes::new(2 + 4, 2);
        let string_a = FlatString::<u16>::new_in_place(&mut mem_a, flat_string!("abcd")).unwrap();

        let mut mem_b = AlignedBytes::new(2 + 4, 2);
        let string_b = FlatString::<u16>::new_in_place(&mut mem_b, flat_string!("abcd")).unwrap();

        let mut mem_c = AlignedBytes::new(2 + 2, 2);
        let string_c = FlatString::<u16>::new_in_place(&mut mem_c, flat_string!("ab")).unwrap();

        assert_eq!(string_a, string_b);
        assert_ne!(string_a, string_c);
        assert_ne!(string_b, string_c);

        string_b.clear();
        assert_ne!(string_a, string_b);
    }
}
