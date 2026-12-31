use super::tests::generate_tests;
use flatty::{flat, FlatVec};

#[flat(sized = false, default = true)]
#[derive(Debug, PartialEq, Eq)]
pub struct UnsizedStruct {
    pub a: u8,
    b: u16,
    c: FlatVec<u64, u32>,
}

generate_tests!();

#[test]
fn tuple_default_preserves_tail_alignment() {
    use flatty::{prelude::*, Aligned};

    #[flat(sized = false, default = true)]
    struct Tuple(u8, FlatVec<u16, u8>);

    let mut storage = Aligned::new(8, Tuple::ALIGN);
    let value = Tuple::default_in_place(&mut storage).unwrap();
    assert_eq!(value.0, 0);
    assert!(value.1.is_empty());
    value.1.push(9).unwrap();
    assert_eq!(value.1.as_slice(), [9]);
}
