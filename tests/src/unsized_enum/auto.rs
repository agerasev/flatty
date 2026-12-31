use super::tests::generate_tests;
use flatty::{flat, FlatVec};

#[flat(sized = false, default = true)]
enum UnsizedEnum {
    #[default]
    A,
    B(u8, u16),
    C {
        offset: u32,
        bytes: FlatVec<u8, u16>,
    },
}

// Run the same tests against the handwritten implementation.
use unsized_enum::{
    init::{B as UnsizedEnumInitB, C as UnsizedEnumInitC},
    Mut as UnsizedEnumMut, Ref as UnsizedEnumRef, Tag as UnsizedEnumTag,
};

generate_tests!(view, view_mut);

#[test]
fn nested_emplacement_and_validation_report_the_same_byte() {
    use flatty::{emplacer::from_fn, error::ErrorKind, prelude::*, wire::Bool, Aligned};

    #[flat(sized = false)]
    struct Payload {
        number: u16,
        flags: FlatVec<Bool, u8>,
    }
    #[flat(sized = false)]
    enum Packet {
        Empty,
        Data { code: u8, payload: Payload },
    }

    // Both the tag and the code precede a field aligned like u16.
    let len = 2 * Packet::ALIGN + 4;
    let mut bytes = Aligned::zeroed(len, Packet::ALIGN);
    bytes[0] = 1;
    bytes[Packet::ALIGN] = 9;
    bytes[len - 2..].copy_from_slice(&[1, 2]);
    let validation = Packet::validate(&bytes).unwrap_err();
    assert_eq!(validation.kind, ErrorKind::InvalidData);
    assert_eq!(validation.pos, len - 1);

    let mut storage = Aligned::new(bytes.len(), Packet::ALIGN);
    let init = packet::init::Data {
        code: 9u8,
        payload: payload::Init {
            number: 0u16,
            flags: from_fn::<FlatVec<Bool, u8>>(|bytes| {
                bytes.copy_from_slice(&[1, 2]);
                Ok(())
            }),
        },
    };
    let emplacement = Packet::new_in_place(&mut storage, init).err().unwrap();
    assert_eq!(emplacement, validation);
}
