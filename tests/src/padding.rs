use core::mem::{align_of, size_of, MaybeUninit};
use flatty::{error::ErrorKind, flat, prelude::*, wire::Bool, Aligned, FlatString, FlatVec, FlatWrap};

#[flat]
#[derive(Debug)]
struct Padded {
    first: Bool,
    n: u16,
    last: Bool,
}

#[test]
fn validate_skips_internal_and_trailing_padding() {
    // At alignment two, bytes 1 and 5 are padding. Leave them uninitialized.
    assert_eq!(size_of::<Padded>(), 6);
    let mut storage = Aligned::new(core::mem::size_of::<Padded>(), Padded::ALIGN);
    storage[0].write(1);
    storage[2].write(7);
    storage[3].write(8);
    storage[4].write(0);

    // Every field of Padded is initialized. Its padding need never be read.
    let p = unsafe { Padded::from_mut_uninit_bytes(&mut storage) }.unwrap();
    assert_eq!(p.n, u16::from_ne_bytes([7, 8]));
    *p = Padded {
        first: Bool::False,
        n: 9,
        last: Bool::True,
    };
    let mut copy = Aligned::new(core::mem::size_of::<Padded>(), Padded::ALIGN);
    copy.copy_from_slice(p.as_uninit_bytes());
    let copied = unsafe { Padded::from_uninit_bytes(&copy) }.unwrap();
    assert_eq!(copied.n, 9);
    unsafe { Padded::validate_ptr(copied) }.unwrap();

    // Invalid initialized data must be rejected at the same field by both APIs.
    copy[4].write(2);
    let err = unsafe { Padded::validate_uninit(&copy) }.unwrap_err();
    let initialized = Aligned::from_slice(&[0, 0xff, 0, 0, 2, 0xff], Padded::ALIGN);
    assert_eq!(err, Padded::validate(&initialized).unwrap_err());
    assert_eq!((err.kind, err.pos), (ErrorKind::InvalidData, 4));
}

#[test]
fn nested_padded_values_in_vector() {
    type Items = FlatVec<[Padded; 2], u8>;
    let mut storage = Aligned::new(Items::MIN_SIZE + 2 * core::mem::size_of::<Padded>(), Items::ALIGN);
    let items = Items::default_in_place(&mut storage).unwrap();
    let item = || Padded {
        first: Bool::False,
        n: 17,
        last: Bool::True,
    };
    items.push([item(), item()]).unwrap();
    items[0][1] = item();
    // The initialized elements determine exactly which fields may be read.
    let items = unsafe { Items::from_uninit_bytes(&storage) }.unwrap();
    assert_eq!(items[0][1].n, 17);
}

#[flat]
enum Message {
    Empty,
    Payload(Padded),
}

#[test]
fn validation_ignores_inactive_variant() {
    let mut storage = Aligned::new(core::mem::size_of::<Message>(), Message::ALIGN);
    Message::new_in_place(&mut storage, Message::Empty).unwrap();
    // The empty variant requires only the tag.
    assert!(matches!(unsafe { Message::from_uninit_bytes(&storage) }, Ok(Message::Empty)));
    storage[0].write(255);
    assert_eq!(
        unsafe { Message::validate_uninit(&storage) }.unwrap_err().kind,
        ErrorKind::InvalidEnumTag
    );

    let msg = Message::Payload(Padded {
        first: Bool::True,
        n: 11,
        last: Bool::False,
    });
    let encoded = Message::new_in_place(&mut storage, msg).unwrap();
    assert!(matches!(encoded, Message::Payload(p) if p.n == 11));
    unsafe { Message::validate_uninit(&storage) }.unwrap();
}

#[test]
fn aligned_storage_and_empty_slices() {
    let bytes = Aligned::zeroed(8, 8);
    assert_eq!(&*bytes, &[0; 8]);
    let mut empty = Aligned::new(0, 8);
    assert_eq!(empty.as_ptr().align_offset(8), 0);
    <()>::new_in_place(&mut empty, ()).unwrap();
    let init = Aligned::from_slice(&[], 8);
    assert!(init.is_empty());
    assert_eq!(init.as_ptr().align_offset(8), 0);
}

#[test]
fn check_layout_before_validation() {
    let mut storage = Aligned::zeroed(core::mem::size_of::<Padded>() + 1, align_of::<Padded>());
    storage[0] = 2;
    for (bytes, expected) in [
        (&storage[1..], ErrorKind::BadAlign),
        (&storage[..1], ErrorKind::InsufficientSize),
    ] {
        assert_eq!(Padded::validate(bytes).unwrap_err().kind, expected);
        let raw = flatty::utils::mem::as_uninit_bytes(bytes);
        assert_eq!(unsafe { Padded::validate_uninit(raw) }.unwrap_err().kind, expected);
    }
}

#[test]
fn portable_vectors_and_strings_initialize_spare_bytes() {
    let mut storage = [MaybeUninit::uninit(); 5];
    let vec = FlatVec::<Bool, u8>::default_in_place(&mut storage).unwrap();
    assert_eq!(vec.as_bytes(), &[0; 5]);
    vec.push(Bool::True).unwrap();
    assert_eq!(vec.as_bytes(), &[1, 1, 0, 0, 0]);
    let text = FlatString::<u8>::default_in_place(&mut storage).unwrap();
    text.push_str("hi").unwrap();
    assert_eq!(text.as_bytes(), &[2, b'h', b'i', 0, 0]);
    assert!(FlatString::<u8>::validate(&[1, 0xff]).is_err());
}

#[test]
fn portable_mutation_and_failed_emplacement() {
    let mut bytes = [0; 3];
    type Message = FlatVec<Bool, u8>;
    let too_many = flatty::flat_vec![Bool::True; 4];
    assert!(Message::new_in_place_bytes(&mut bytes, too_many).is_err());
    assert_eq!(bytes, [0; 3]);
    let mut wrapped = FlatWrap::<Message, _>::from_wrapped_bytes(&mut bytes[..]).unwrap();
    wrapped.push(Bool::True).unwrap();
    let bytes = wrapped.into_inner();
    assert_eq!(bytes, [1, 1, 0]);
    Message::from_mut_bytes(bytes).unwrap()[0] = Bool::False;
    assert_eq!(bytes, [1, 0, 0]);
}

#[test]
fn initialized_spare_slots_survive_transfers() {
    let mut portable = FlatWrap::<FlatVec<u8, u8>, _>::new_in_place_bytes(vec![9; 4], flatty::vec::Empty).unwrap();
    let mut storage = Aligned::new(4, 2);
    let native = FlatVec::<u8, u16>::default_in_place(&mut storage).unwrap();
    core::mem::swap(
        &mut portable.free_space_as_mut_slice()[0],
        &mut native.free_space_as_mut_slice()[0],
    );
    assert_eq!(portable.as_bytes(), &[0; 4]);
}

#[test]
fn vector_round_trip_preserves_capacity_with_trailing_padding() {
    type Items = FlatVec<[u8; 3], u32>;
    let mut storage = Aligned::new(8, Items::ALIGN);
    let items = Items::default_in_place(&mut storage).unwrap();
    items.push([1, 2, 3]).unwrap();
    let raw = items.as_uninit_bytes();
    assert_eq!(raw.len(), core::mem::size_of_val(items));
    let copied = unsafe { Items::from_uninit_bytes(raw) }.unwrap();
    assert_eq!(copied.as_slice(), [[1, 2, 3]]);
}

#[test]
fn padded_enum_initializers_work_in_both_directions_of_nesting() {
    use flatty::emplacer::from_fn;

    #[flat(tag_type = "u16")]
    #[allow(dead_code)]
    enum Event<T> {
        Empty,
        Item { index: u8, value: T },
        Flag(Bool),
    }

    #[flat]
    struct Packet {
        code: u8,
        event: Event<Padded>,
    }

    let mut storage = Aligned::new(size_of::<Packet>(), Packet::ALIGN);
    let packet = Packet::new_in_place(
        &mut storage,
        packet::Init {
            code: 7u8,
            event: event::init::Item {
                index: 1u8,
                value: padded::Init {
                    first: Bool::True,
                    n: 64u16,
                    last: Bool::False,
                },
            },
        },
    )
    .unwrap();
    assert_eq!(packet.event.tag(), event::Tag::Item);
    let event::Mut::Item { index, value } = packet.event.view_mut() else {
        panic!()
    };
    *index += 1;
    value.n += 1;
    assert!(matches!(packet.event.view(), event::Ref::Item { index: 2, value } if value.n == 65));
    // SAFETY: successful emplacement initializes the tag and all active fields.
    unsafe { Packet::validate_uninit(&storage) }.unwrap();

    let event = Event::<Padded>::from_init(event::init::Empty).unwrap();
    assert!(matches!(event, Event::Empty));
    let event = Event::<Padded>::from_init(event::init::Flag(from_fn::<Bool>(|bytes| {
        bytes[0] = 1;
        Ok(())
    })))
    .unwrap();
    assert!(matches!(event, Event::Flag(Bool::True)));
}

#[test]
fn generated_size_hints_follow_the_active_layout() {
    use flatty::Emplacer;

    #[flat(sized = false)]
    struct Record {
        field: u32,
        tail: FlatVec<u8, u8>,
    }
    #[flat(sized = false)]
    enum Frame {
        Idle,
        Value { id: u16, record: Record },
        Text(FlatString<u8>),
    }
    fn check<T: Flat + ?Sized>(init: impl Emplacer<T>, expected: usize) {
        assert_eq!(init.size_hint(), Some(expected));
        let mut bytes = Aligned::new(expected, T::ALIGN);
        assert_eq!(init.emplace(&mut bytes).unwrap().size(), expected);
    }
    let record = || record::Init {
        field: 1u32,
        tail: flatty::flat_vec![7u8; 4],
    };
    check::<Padded>(
        padded::Init {
            first: Bool::True,
            n: 1u16,
            last: Bool::False,
        },
        6,
    );
    check::<Message>(message::init::Empty, size_of::<Message>());
    check::<Record>(record(), 12);
    check::<Frame>(frame::init::Idle, 4);
    check::<Frame>(
        frame::init::Value {
            id: 2u16,
            record: record(),
        },
        20,
    );
    check::<Frame>(frame::init::Text(flatty::string::FromStr("abcd")), 12);
    let common = frame::Init::<u16, _, flatty::string::FromStr<&str>>::Value { id: 0, record: record() };
    check::<Frame>(common, 20);

    let unknown = frame::init::Text(flatty::emplacer::from_fn::<FlatString<u8>>(|_| Ok(())));
    assert_eq!(<_ as Emplacer<Frame>>::size_hint(&unknown), None);
}
