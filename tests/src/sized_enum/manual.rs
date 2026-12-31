use super::tests::generate_tests;
use core::mem::MaybeUninit;
use flatty::{
    error::{Error, ErrorKind},
    prelude::*,
};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[repr(C, u8)]
enum SizedEnum {
    #[default]
    A,
    B(u16, u8),
    C {
        a: u8,
        b: u16,
    },
    D(u32),
}

unsafe impl FlatValidate for SizedEnum {
    unsafe fn validate_unchecked(bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        // Each payload consists entirely of integers. Only the tag is restricted.
        match unsafe { u8::from_uninit_bytes_unchecked(bytes) } {
            0..=3 => Ok(()),
            _ => Err(Error {
                kind: ErrorKind::InvalidEnumTag,
                pos: 0,
            }),
        }
    }
}

unsafe impl Flat for SizedEnum {}

generate_tests!();
