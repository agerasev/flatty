use super::tests::generate_tests;
use core::{alloc::Layout, mem::MaybeUninit};
use flatty::{
    error::{Error, ErrorKind},
    prelude::*,
    utils::{
        floor_mul,
        layout::{tail, Fields},
    },
    Emplacer, FlatVec,
};

#[repr(C)]
struct UnsizedEnum {
    tag: UnsizedEnumTag,
    _align: [UnsizedEnumAlignAs; 0],
    data: [MaybeUninit<u8>],
}

#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum UnsizedEnumTag {
    #[default]
    A = 0,
    B,
    C,
}

unsafe impl FlatValidate for UnsizedEnumTag {
    unsafe fn validate_unchecked(__bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        u8::validate_unchecked(__bytes)?;
        let tag = u8::from_uninit_bytes_unchecked(__bytes);
        if *tag < 3 {
            Ok(())
        } else {
            Err(Error {
                kind: ErrorKind::InvalidEnumTag,
                pos: 0,
            })
        }
    }
}

unsafe impl Flat for UnsizedEnumTag {}

#[allow(dead_code)]
enum UnsizedEnumRef<'a> {
    A,
    B(&'a u8, &'a u16),
    C { offset: &'a u32, bytes: &'a FlatVec<u8, u16> },
}

#[allow(dead_code)]
enum UnsizedEnumMut<'a> {
    A,
    B(&'a mut u8, &'a mut u16),
    C {
        offset: &'a mut u32,
        bytes: &'a mut FlatVec<u8, u16>,
    },
}

#[repr(C)]
struct UnsizedEnumAlignAs(u8, u8, u16, u32, <FlatVec<u8, u16> as FlatLayout>::AlignAs);

unsafe impl Send for UnsizedEnum {}
unsafe impl Sync for UnsizedEnum {}

#[allow(dead_code)]
enum UnsizedEnumInit<B0, B1, CA, CB> {
    A,
    B(B0, B1),
    C { offset: CA, bytes: CB },
}

#[allow(dead_code)]
struct UnsizedEnumInitA;

#[allow(dead_code)]
struct UnsizedEnumInitB<B0, B1>(pub B0, pub B1);

#[allow(dead_code)]
struct UnsizedEnumInitC<CA, CB> {
    pub offset: CA,
    pub bytes: CB,
}

impl From<UnsizedEnumInitA> for UnsizedEnumInit<!, !, !, !> {
    fn from(_: UnsizedEnumInitA) -> Self {
        Self::A
    }
}

impl<B0, B1> From<UnsizedEnumInitB<B0, B1>> for UnsizedEnumInit<B0, B1, !, !> {
    fn from(this: UnsizedEnumInitB<B0, B1>) -> Self {
        Self::B(this.0, this.1)
    }
}

impl<CA, CB> From<UnsizedEnumInitC<CA, CB>> for UnsizedEnumInit<!, !, CA, CB> {
    fn from(this: UnsizedEnumInitC<CA, CB>) -> Self {
        Self::C {
            offset: this.offset,
            bytes: this.bytes,
        }
    }
}

unsafe impl Emplacer<UnsizedEnum> for UnsizedEnumInitA {
    unsafe fn emplace_unchecked(self, __bytes: &mut [MaybeUninit<u8>]) -> Result<&mut UnsizedEnum, Error> {
        UnsizedEnumInit::from(self).emplace_unchecked(__bytes)
    }
}

unsafe impl<B0, B1> Emplacer<UnsizedEnum> for UnsizedEnumInitB<B0, B1>
where
    B0: Emplacer<u8>,
    B1: Emplacer<u16>,
{
    unsafe fn emplace_unchecked(self, __bytes: &mut [MaybeUninit<u8>]) -> Result<&mut UnsizedEnum, Error> {
        UnsizedEnumInit::from(self).emplace_unchecked(__bytes)
    }
}

unsafe impl<CA, CB> Emplacer<UnsizedEnum> for UnsizedEnumInitC<CA, CB>
where
    CA: Emplacer<u32>,
    CB: Emplacer<FlatVec<u8, u16>>,
{
    unsafe fn emplace_unchecked(self, __bytes: &mut [MaybeUninit<u8>]) -> Result<&mut UnsizedEnum, Error> {
        UnsizedEnumInit::from(self).emplace_unchecked(__bytes)
    }
}

impl<B0, B1, CA, CB> UnsizedEnumInit<B0, B1, CA, CB> {
    fn tag(&self) -> UnsizedEnumTag {
        match self {
            Self::A => UnsizedEnumTag::A,
            Self::B(..) => UnsizedEnumTag::B,
            Self::C { .. } => UnsizedEnumTag::C,
        }
    }
}

unsafe impl<B0, B1, CA, CB> Emplacer<UnsizedEnum> for UnsizedEnumInit<B0, B1, CA, CB>
where
    B0: Emplacer<u8>,
    B1: Emplacer<u16>,
    CA: Emplacer<u32>,
    CB: Emplacer<FlatVec<u8, u16>>,
{
    unsafe fn emplace_unchecked(self, __bytes: &mut [MaybeUninit<u8>]) -> Result<&mut UnsizedEnum, Error> {
        let len = floor_mul(__bytes.len(), UnsizedEnum::ALIGN);
        let __bytes = &mut __bytes[..len];
        self.tag().emplace_unchecked(__bytes)?;
        let payload = &mut __bytes[UnsizedEnum::DATA_OFFSET..];
        match self {
            Self::A => (),
            Self::B(b0, b1) => {
                let layout = UnsizedEnum::B_FIELDS;
                layout.check_len(payload.len(), UnsizedEnum::DATA_OFFSET)?;
                let [x, y] = layout.split_mut(payload);
                b0.emplace_unchecked(x).map_err(|e| e.offset(UnsizedEnum::DATA_OFFSET))?;
                b1.emplace_unchecked(y)
                    .map_err(|e| e.offset(UnsizedEnum::DATA_OFFSET + layout.offsets[1]))?;
            }
            Self::C { offset, bytes } => {
                let layout = UnsizedEnum::C_FIELDS;
                layout.check_len(payload.len(), UnsizedEnum::DATA_OFFSET)?;
                let [x, y] = layout.split_mut(payload);
                offset.emplace_unchecked(x).map_err(|e| e.offset(UnsizedEnum::DATA_OFFSET))?;
                bytes
                    .emplace_unchecked(y)
                    .map_err(|e| e.offset(UnsizedEnum::DATA_OFFSET + layout.offsets[1]))?;
            }
        }
        Ok(unsafe { UnsizedEnum::from_mut_uninit_bytes_unchecked(__bytes) })
    }
}

impl UnsizedEnum {
    const DATA_OFFSET: usize = size_of::<UnsizedEnumTag>().next_multiple_of(Self::ALIGN);
    const B_FIELDS: Fields<2> = Fields::new([Layout::new::<u8>(), Layout::new::<u16>()]);
    const C_FIELDS: Fields<2> = Fields::new([Layout::new::<u32>(), tail::<FlatVec<u8, u16>>()]);

    pub fn tag(&self) -> UnsizedEnumTag {
        self.tag
    }

    pub fn as_ref(&self) -> UnsizedEnumRef<'_> {
        match self.tag {
            UnsizedEnumTag::A => UnsizedEnumRef::A,
            UnsizedEnumTag::B => {
                let (x, y) = self.data.split_at(Self::B_FIELDS.offsets[1]);
                unsafe { UnsizedEnumRef::B(u8::from_uninit_bytes_unchecked(x), u16::from_uninit_bytes_unchecked(y)) }
            }
            UnsizedEnumTag::C => {
                let (x, y) = self.data.split_at(Self::C_FIELDS.offsets[1]);
                unsafe {
                    UnsizedEnumRef::C {
                        offset: u32::from_uninit_bytes_unchecked(x),
                        bytes: FlatVec::from_uninit_bytes_unchecked(y),
                    }
                }
            }
        }
    }

    pub fn as_mut(&mut self) -> UnsizedEnumMut<'_> {
        match self.tag {
            UnsizedEnumTag::A => UnsizedEnumMut::A,
            UnsizedEnumTag::B => {
                let [x, y] = Self::B_FIELDS.split_mut(&mut self.data);
                unsafe {
                    UnsizedEnumMut::B(
                        u8::from_mut_uninit_bytes_unchecked(x),
                        u16::from_mut_uninit_bytes_unchecked(y),
                    )
                }
            }
            UnsizedEnumTag::C => {
                let [x, y] = Self::C_FIELDS.split_mut(&mut self.data);
                unsafe {
                    UnsizedEnumMut::C {
                        offset: u32::from_mut_uninit_bytes_unchecked(x),
                        bytes: FlatVec::from_mut_uninit_bytes_unchecked(y),
                    }
                }
            }
        }
    }
}

unsafe impl FlatLayout for UnsizedEnum {
    type AlignAs = UnsizedEnumAlignAs;
    const MIN_SIZE: usize = Self::DATA_OFFSET;

    fn size(&self) -> usize {
        let payload = match self.as_ref() {
            UnsizedEnumRef::A => 0,
            UnsizedEnumRef::B(..) => Self::B_FIELDS.min_size,
            UnsizedEnumRef::C { bytes, .. } => Self::C_FIELDS.offsets[1] + bytes.size(),
        };
        (Self::DATA_OFFSET + payload).next_multiple_of(Self::ALIGN)
    }

    unsafe fn ptr_from_bytes(bytes: *mut [u8]) -> *mut Self {
        let len = floor_mul(bytes.len() - Self::DATA_OFFSET, Self::ALIGN);
        bytes.cast::<u8>().cast_slice(len) as *mut Self
    }
}

unsafe impl FlatValidate for UnsizedEnum {
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        UnsizedEnumTag::validate_unchecked(bytes)?;
        let tag = UnsizedEnumTag::from_uninit_bytes_unchecked(bytes);
        let data = &bytes[Self::DATA_OFFSET..floor_mul(bytes.len(), Self::ALIGN)];
        match tag {
            UnsizedEnumTag::A => Ok(()),
            UnsizedEnumTag::B => Self::B_FIELDS.check_len(data.len(), Self::DATA_OFFSET),
            UnsizedEnumTag::C => {
                Self::C_FIELDS.check_len(data.len(), Self::DATA_OFFSET)?;
                let offset = Self::C_FIELDS.offsets[1];
                FlatVec::<u8, u16>::validate_unchecked(&data[offset..]).map_err(|e| e.offset(Self::DATA_OFFSET + offset))
            }
        }
    }
}

impl FlatDefault for UnsizedEnum {
    type DefaultEmplacer = UnsizedEnumInitA;
    fn default_emplacer() -> Self::DefaultEmplacer {
        UnsizedEnumInitA
    }
}

unsafe impl Flat for UnsizedEnum {}

generate_tests!();
