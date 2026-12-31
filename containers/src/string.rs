use core::{
    fmt::{self, Display, Formatter, Write},
    mem::{size_of, MaybeUninit},
    ops::{Deref, DerefMut},
    str::from_utf8,
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{AsBytes, Flat, FlatDefault, FlatLayout, FlatValidate, Portable, Unaligned},
    utils::floor_mul,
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

unsafe impl<L: Flat + Length> FlatLayout for FlatString<L> {
    type AlignAs = L;
    const ALIGN: usize = GenericString::<[u8], L>::ALIGN;
    const MIN_SIZE: usize = GenericString::<[u8], L>::DATA_OFFSET;

    fn size(&self) -> usize {
        Self::MIN_SIZE + self.len()
    }

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        let capacity = floor_mul(bytes.len() - Self::MIN_SIZE, Self::ALIGN);
        unsafe { GenericString::<[u8], L>::ptr_from_raw_parts(bytes.cast(), capacity) as *mut Self }
    }
}

pub struct Empty;
pub struct FromStr<S: AsRef<str>>(pub S);

unsafe impl<L: Flat + Length> Emplacer<FlatString<L>> for Empty {
    fn size_hint(&self) -> Option<usize> {
        Some(FlatString::<L>::MIN_SIZE)
    }

    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatString<L>, Error> {
        // The entire tail, including spare capacity, is stored as [u8].
        let len = floor_mul(bytes.len(), FlatString::<L>::ALIGN);
        bytes[size_of::<L>()..len].fill(MaybeUninit::new(0));
        unsafe { (bytes.as_mut_ptr() as *mut L).write(L::ZERO) };
        Ok(unsafe { FlatString::from_mut_uninit_bytes_unchecked(bytes) })
    }
}

unsafe impl<L: Flat + Length, S: AsRef<str>> Emplacer<FlatString<L>> for FromStr<S> {
    fn size_hint(&self) -> Option<usize> {
        let len = self.0.as_ref().len();
        L::from_usize(len)?;
        FlatString::<L>::MIN_SIZE
            .checked_add(len)?
            .checked_next_multiple_of(FlatString::<L>::ALIGN)
    }

    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut FlatString<L>, Error> {
        let text = self.0.as_ref();
        if L::from_usize(text.len()).is_none() {
            return Err(Error {
                kind: ErrorKind::LengthOverflow,
                pos: 0,
            });
        }
        let vec = unsafe { <Empty as Emplacer<FlatString<L>>>::emplace_unchecked(Empty, bytes) }?;
        vec.push_str(text).map_err(|_| Error {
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
        let len = unsafe { L::from_uninit_bytes_unchecked(bytes) }.to_usize().ok_or(Error {
            kind: ErrorKind::LengthOverflow,
            pos: 0,
        })?;
        let data = &bytes[Self::MIN_SIZE..];
        if len > floor_mul(data.len(), Self::ALIGN) {
            return Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos: Self::MIN_SIZE,
            });
        }
        // Only the occupied UTF-8 bytes need to be inspected.
        let text = unsafe { data[..len].assume_init_ref() };
        match from_utf8(text) {
            Ok(_) => Ok(()),
            Err(e) => Err(Error {
                kind: ErrorKind::InvalidData,
                pos: Self::MIN_SIZE + e.valid_up_to(),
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
    use crate::bytes::Aligned;

    #[test]
    fn initialization_preserves_unaligned_suffix() {
        let mut bytes = Aligned::from_slice(&[0xff; 10], 4);
        let value = FlatString::<u32>::new_in_place_bytes(&mut bytes, FromStr("a")).unwrap();
        assert_eq!(value.as_bytes().len(), 8);
        assert_eq!(&bytes[8..], &[0xff; 2]);
    }

    #[test]
    fn length_overflow_counts_utf8_bytes() {
        type S = FlatString<u8>;
        let text = "é".repeat(128);
        let mut bytes = [0u8; 300];
        for size in [2, 300] {
            let err = S::new_in_place_bytes(&mut bytes[..size], FromStr(&text)).unwrap_err();
            assert_eq!(err.kind, ErrorKind::LengthOverflow);
        }
        let err = S::new_in_place_bytes(&mut bytes[..2], FromStr("é")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InsufficientSize);
    }

    #[test]
    fn push_str() {
        let mut bytes = Aligned::new(4 + 8, 4);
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
        let mut mem_a = Aligned::new(2 + 4, 2);
        let string_a = FlatString::<u16>::new_in_place(&mut mem_a, flat_string!("abcd")).unwrap();

        let mut mem_b = Aligned::new(2 + 4, 2);
        let string_b = FlatString::<u16>::new_in_place(&mut mem_b, flat_string!("abcd")).unwrap();

        let mut mem_c = Aligned::new(2 + 2, 2);
        let string_c = FlatString::<u16>::new_in_place(&mut mem_c, flat_string!("ab")).unwrap();

        assert_eq!(string_a, string_b);
        assert_ne!(string_a, string_c);
        assert_ne!(string_b, string_c);

        string_b.clear();
        assert_ne!(string_a, string_b);
    }
}
