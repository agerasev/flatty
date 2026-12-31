use super::tests::generate_tests;
use core::mem::{offset_of, MaybeUninit};
use flatty::{prelude::*, utils::floor_mul, Emplacer, Error, FlatVec};

#[derive(Debug, PartialEq, Eq)]
#[repr(C)]
struct UnsizedStruct {
    a: u8,
    b: u16,
    c: FlatVec<u64, u32>,
}

#[repr(C)]
struct AlignAs(u8, u16, <FlatVec<u64, u32> as FlatLayout>::AlignAs);

struct UnsizedStructInit<A, B, C> {
    a: A,
    b: B,
    c: C,
}

unsafe impl<A, B, C> Emplacer<UnsizedStruct> for UnsizedStructInit<A, B, C>
where
    A: Emplacer<u8>,
    B: Emplacer<u16>,
    C: Emplacer<FlatVec<u64, u32>>,
{
    unsafe fn emplace_unchecked(self, bytes: &mut [MaybeUninit<u8>]) -> Result<&mut UnsizedStruct, Error> {
        let len = floor_mul(bytes.len(), UnsizedStruct::ALIGN);
        let bytes = &mut bytes[..len];
        let b = offset_of!(UnsizedStruct, b);
        let c = UnsizedStruct::LAST_FIELD_OFFSET;
        self.a.emplace_unchecked(&mut bytes[..b])?;
        self.b.emplace_unchecked(&mut bytes[b..c]).map_err(|e| e.offset(b))?;
        self.c.emplace_unchecked(&mut bytes[c..]).map_err(|e| e.offset(c))?;
        Ok(unsafe { UnsizedStruct::from_mut_uninit_bytes_unchecked(bytes) })
    }
}

impl UnsizedStruct {
    // The surrogate has the exact sized prefix and the same tail alignment.
    const LAST_FIELD_OFFSET: usize = offset_of!(AlignAs, 2);
}

unsafe impl FlatLayout for UnsizedStruct {
    type AlignAs = AlignAs;
    const MIN_SIZE: usize = (Self::LAST_FIELD_OFFSET + FlatVec::<u64, u32>::MIN_SIZE).next_multiple_of(Self::ALIGN);

    fn size(&self) -> usize {
        (Self::LAST_FIELD_OFFSET + self.c.size()).next_multiple_of(Self::ALIGN)
    }

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        let offset = Self::LAST_FIELD_OFFSET;
        let len = floor_mul(bytes.len(), Self::ALIGN);
        let tail = bytes.cast::<u8>().add(offset).cast_slice(len - offset);
        FlatVec::<u64, u32>::ptr_from_bytes(tail).byte_sub(offset) as *mut Self
    }
}

unsafe impl FlatValidate for UnsizedStruct {
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        let len = floor_mul(bytes.len(), Self::ALIGN);
        let offset = Self::LAST_FIELD_OFFSET;
        FlatVec::<u64, u32>::validate_unchecked(&bytes[offset..len]).map_err(|e| e.offset(offset))
    }
}

impl FlatDefault for UnsizedStruct {
    type DefaultEmplacer = UnsizedStructInit<u8, u16, <FlatVec<u64, u32> as FlatDefault>::DefaultEmplacer>;
    fn default_emplacer() -> Self::DefaultEmplacer {
        UnsizedStructInit {
            a: u8::default(),
            b: u16::default(),
            c: <FlatVec<u64, u32> as FlatDefault>::default_emplacer(),
        }
    }
}

unsafe impl Flat for UnsizedStruct {}

generate_tests!();
