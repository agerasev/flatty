use flatty::{flat, prelude::*, Aligned, FlatVec};

mod protocol {
    use super::*;

    #[flat(default = true)]
    struct Prefix(u16);

    #[flat(sized = false, default = true)]
    pub struct Record<T: Flat> {
        prefix: Prefix,
        pub value: T,
        pub data: FlatVec<u8, u8>,
    }
}

#[flat]
struct NoDefault(u8);

#[test]
fn named_default_emplacer_hides_private_types_and_limits_generic_bounds() {
    type Record = protocol::Record<u8>;
    let init: protocol::record::DefaultInit = Record::default_emplacer();
    let mut buffer = Aligned::new(Record::MIN_SIZE + 8, Record::ALIGN);
    let value = Record::new_in_place(&mut buffer, init).unwrap();
    assert_eq!(value.value, 0);
    assert!(value.data.is_empty());
    assert_eq!(core::mem::size_of::<protocol::record::DefaultInit>(), 0);
    // The type and its layout are available even if it cannot be defaulted.
    assert_eq!(Record::MIN_SIZE, protocol::Record::<NoDefault>::MIN_SIZE);
}

#[test]
fn only_the_selected_variant_requires_defaults() {
    #[flat(sized = false, default = true)]
    enum Event<T: Flat> {
        Other(T),
        #[default]
        Payload {
            id: u8,
            data: FlatVec<T, u8>,
        },
    }

    type Message = Event<NoDefault>;
    let mut bytes = Aligned::new(Message::MIN_SIZE + 8, Message::ALIGN);
    let value = Message::new_in_place(&mut bytes, event::DefaultInit).unwrap();
    let event::Ref::Payload { id, data } = value.view() else {
        panic!()
    };
    assert_eq!(*id, 0);
    assert!(data.is_empty());
}

#[test]
fn native_enums_accept_payload_defaults() {
    #[flat(default = true)]
    enum Command<T> {
        Other(T),
        #[default]
        Set {
            value: u16,
        },
    }

    #[flat]
    #[derive(Default)]
    enum Tuple {
        #[default]
        Set(u8),
    }

    assert!(matches!(Command::<NoDefault>::default(), Command::Set { value: 0 }));
    let _ = Command::Other(NoDefault(1));
    let Tuple::Set(value) = Tuple::default();
    assert_eq!(value, 0);
}

#[test]
fn unsized_derives_use_only_the_active_payload() {
    use std::hash::{DefaultHasher, Hash, Hasher};

    #[flat(sized = false, wire = true)]
    #[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    enum State<T: Wire> {
        Idle,
        Value(T),
    }

    let a = State::<u8>::from_bytes(&[1, 7, 0, 0]).unwrap();
    let b = State::<u8>::from_bytes(&[1, 7, 9]).unwrap();
    let c = State::<u8>::from_bytes(&[0, 7]).unwrap();
    assert_eq!(format!("{a:?}"), "Value(7)");
    assert_eq!(a, b);
    assert!(c < a);
    let hash = |value: &State<u8>| {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(hash(a), hash(b));
}

#[test]
fn generated_tags_follow_their_integer_representation() {
    #[flat]
    enum Small {
        A,
        B,
    }

    #[flat(tag_type = "u16")]
    enum Wide {
        A,
        B,
    }

    let _ = (Small::A, Wide::A);
    let small = Small::B.tag();
    assert_eq!(small.used_bytes(), [1]);
    assert!(small::Tag::validate(&[2]).is_err());
    assert_eq!(Wide::B.tag().as_bytes(), 1u16.to_ne_bytes());
}
