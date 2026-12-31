use super::tests::generate_tests;
use flatty::{flat, FlatVec};

#[flat(sized = false, default = true)]
#[derive(Debug, PartialEq, Eq)]
pub struct UnsizedStruct {
    pub a: u8,
    b: u16,
    c: FlatVec<u64, u32>,
}

// Run the same tests against the handwritten implementation.
use unsized_struct::Init as UnsizedStructInit;

generate_tests!();

mod private_fields {
    use flatty::{flat, FlatVec};

    #[flat]
    struct Prefix(u32);

    #[flat(sized = false)]
    pub struct Record {
        prefix: Prefix,
        pub bytes: FlatVec<u8, u8>,
    }

    #[test]
    fn public_layout_can_use_a_private_field_type() {
        use flatty::{flat_vec, Aligned, FlatLayout};

        let mut storage = Aligned::new(Record::MIN_SIZE + Record::ALIGN, Record::ALIGN);
        let init = record::Init {
            prefix: prefix::Init(42u32),
            bytes: flat_vec![7u8],
        };
        let value = Record::new_in_place(&mut storage, init).unwrap();
        assert_eq!(value.prefix.0, 42);
        assert_eq!(value.bytes.as_slice(), [7]);
    }
}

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
