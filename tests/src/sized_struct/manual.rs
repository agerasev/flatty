use super::tests::generate_tests;
use core::mem::MaybeUninit;
use flatty::{prelude::*, Error};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[repr(C)]
struct SizedStruct {
    a: u8,
    b: u16,
    c: u32,
    d: [u64; 4],
}

unsafe impl FlatValidate for SizedStruct {
    unsafe fn validate_unchecked(_bytes: &[MaybeUninit<u8>]) -> Result<(), Error> {
        // All fields are integers or arrays of integers. Every bit pattern is valid.
        Ok(())
    }
}

unsafe impl Flat for SizedStruct {}

generate_tests!();
