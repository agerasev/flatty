use crate::le;
use core::mem::align_of_val;
use flatty_base::traits::*;
use flatty_containers::vec::FlatVec;

#[test]
fn vec() {
    let mut bytes = [0u8; 2 + 3 * 4];
    let flat_vec = FlatVec::<le::I32, le::U16>::default_in_place_bytes(&mut bytes).unwrap();

    flat_vec.push(le::I32::from(0)).unwrap();
    flat_vec.push(le::I32::from(1)).unwrap();
    flat_vec.push(le::I32::from(2)).unwrap();
    assert!(flat_vec.push(le::I32::from(3)).is_err());

    assert_eq!(FlatVec::<le::I32, le::U16>::ALIGN, 1);
    assert_eq!(align_of_val(flat_vec), 1);
}

#[test]
fn float_comparisons_follow_native_values() {
    let a = le::F32::from(-0.0);
    let b = le::F32::from(0.0);
    assert_eq!(a, b);
    assert_eq!(a.partial_cmp(&b), Some(core::cmp::Ordering::Equal));
    assert_ne!(a.to_array(), b.to_array());

    let nan = crate::be::F64::from(f64::NAN);
    let copy = crate::be::F64::from_array(nan.to_array());
    assert_ne!(nan, copy);
    assert_eq!(nan.partial_cmp(&copy), None);
}

#[test]
fn borrow_and_construct_numbers_from_bytes() {
    let bytes = [1, 2, 3, 4];
    assert_eq!(*le::U32::from_bytes(&bytes).unwrap(), le::U32::from_array(bytes));
    assert_eq!(*le::F32::from_bytes(&bytes).unwrap(), le::F32::from_array(bytes));
}

#[test]
fn wire_lengths_are_checked_in_both_directions() {
    use stavec::traits::Length;
    assert_eq!(crate::be::U16::from_usize(256).unwrap().to_array(), [1, 0]);
    assert!(le::U16::from_usize(65536).is_none());
    assert_eq!(crate::be::U64::MAX.to_usize(), usize::try_from(u64::MAX).ok());

    let mut buffer = [0; 11];
    let vec = FlatVec::<u8, crate::be::U64>::default_in_place_bytes(&mut buffer).unwrap();
    assert_eq!(vec.capacity(), 3);
    vec.push(7).unwrap();
    assert_eq!(vec.used_bytes(), [0, 0, 0, 0, 0, 0, 0, 1, 7]);
    buffer[..8].fill(0xff);
    assert!(FlatVec::<u8, crate::be::U64>::validate(&buffer).is_err());
}

#[test]
fn exact_and_prefix_borrows_distinguish_capacity_from_the_next_message() {
    use crate::{AsBytes, Wire};
    use flatty_base::error::ErrorKind;
    use flatty_containers::vec::FlatVec;

    type Msg = FlatVec<u8, u8>;
    let bytes = [2, 7, 9, 1, 5];
    let (a, rest) = Msg::split_prefix(&bytes).unwrap();
    assert_eq!(a.as_bytes(), [2, 7, 9]);
    assert_eq!(a.capacity(), 2);
    assert_eq!(Msg::from_bytes_exact(rest).unwrap().as_slice(), [5]);
    let err = Msg::from_bytes_exact(&bytes).unwrap_err();
    assert_eq!((err.kind, err.pos), (ErrorKind::InvalidData, 3));
    assert_eq!(Msg::split_prefix(&bytes[..2]).unwrap_err().kind, ErrorKind::InsufficientSize);
    assert_eq!(<()>::split_prefix(&bytes).unwrap_err().kind, ErrorKind::InvalidData);
    assert!(<()>::from_bytes_exact(&[]).is_ok());
}
