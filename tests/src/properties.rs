use flatty::{emplacer::from_fn, error::ErrorKind, flat, prelude::*, wire::Bool, Aligned, Emplacer, FlatVec};

#[flat(as_bytes = true)]
#[derive(Debug)]
struct NativePair {
    first: u16,
    second: u16,
}

#[test]
fn native_bytes_keep_alignment_checks() {
    let mut storage = Aligned::zeroed(core::mem::size_of::<NativePair>() + 1, NativePair::ALIGN);
    if NativePair::ALIGN > 1 {
        let init = from_fn::<NativePair>(|_| panic!("writer must not run"));
        let err = init.emplace_bytes(&mut storage[1..]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::BadAlign);
    }

    let init = from_fn::<NativePair>(|bytes| {
        bytes.copy_from_slice(&[1, 2, 3, 4]);
        Ok(())
    });
    let pair = init.emplace_bytes(&mut storage).unwrap();
    assert_eq!(pair.first, u16::from_ne_bytes([1, 2]));
    pair.second = u16::from_ne_bytes([5, 6]);
    assert_eq!(pair.as_bytes(), [1, 2, 5, 6]);
}

#[flat(as_bytes = true, tag_type = "u16")]
enum NativeCode {
    First(u16),
    Second(u16),
}

#[test]
fn initialized_variants_can_have_a_native_tag() {
    let mut code = NativeCode::First(42);
    assert_eq!(code.as_bytes(), [0u16, 42].as_bytes());
    assert!(matches!(NativeCode::from_bytes(code.as_bytes()), Ok(NativeCode::First(42))));
    code = NativeCode::Second(7);
    assert_eq!(code.as_bytes(), [1u16, 7].as_bytes());
    assert!(matches!(NativeCode::from_bytes(code.as_bytes()), Ok(NativeCode::Second(7))));
}

#[flat(as_bytes = true)]
struct Packet<T: Flat> {
    tag: u8,
    payload: T,
}

#[test]
fn generic_packet_needs_only_initialized_unaligned_fields() {
    fn bytes<T: AsBytes + Unaligned>(packet: &Packet<T>) -> &[u8] {
        packet.as_bytes()
    }
    let packet = Packet {
        tag: 1,
        payload: [2u8, 3],
    };
    assert_eq!(bytes(&packet), [1, 2, 3]);
}

#[flat(portable = true, unaligned = true)]
#[derive(Debug, PartialEq)]
enum Optional {
    Empty,
    Value(Bool),
}

#[test]
fn portable_enum_validates_only_active_storage() {
    fn check<T: Portable + Unaligned>() {}
    check::<Optional>();
    assert_eq!(Optional::from_bytes(&[0, 2]).unwrap(), &Optional::Empty);
    assert_eq!(Optional::from_bytes(&[1, 1]).unwrap(), &Optional::Value(Bool::True));
    assert_eq!(Optional::validate(&[1, 2]).unwrap_err().kind, ErrorKind::InvalidData);
}

#[flat(wire_repr = "WireCommand")]
#[derive(Debug, PartialEq)]
enum Command {
    Stop,
    Toggle(Bool),
    Set { port: u8, value: [u8; 3] },
}

#[test]
fn fixed_width_wire_enum_initializes_only_its_own_reserved_bytes() {
    fn check<T: Wire>() {}
    check::<WireCommand>();
    let stop = WireCommand::from(Command::Stop);
    assert_eq!(stop.used_bytes(), [0; 5]);
    let toggle = WireCommand::from(Command::Toggle(Bool::True));
    assert_eq!(toggle.used_bytes(), [1, 1, 0, 0, 0]);
    let set = WireCommand::from(Command::Set {
        port: 2,
        value: [3, 4, 5],
    });
    assert_eq!(set.used_bytes(), [2, 2, 3, 4, 5]);
    assert_eq!(
        Command::from(set),
        Command::Set {
            port: 2,
            value: [3, 4, 5]
        }
    );

    let old = WireCommand::from_bytes(&[1, 0, 0xaa, 0xbb, 0xcc]).unwrap();
    assert_eq!(Command::from(*old), Command::Toggle(Bool::False));
    assert_eq!(WireCommand::validate(&[1, 2, 0, 0, 0]).unwrap_err().pos, 1);
    assert!(WireCommand::validate(&[3; 5]).is_err());
    assert!(WireCommand::validate(&[0; 4]).is_err());
}

#[test]
fn compact_copy_preserves_uninitialized_variant_storage() {
    let saved = flatty::FlatWrap::copy_from(&Command::Stop);
    assert_eq!(*saved, Command::Stop);
    assert_eq!(saved.as_uninit_bytes().len(), 5);
}

#[flat(sized = false, as_bytes = true)]
enum NativeMessage {
    Empty,
    Value(u32),
}

#[test]
fn aligned_enum_initializes_gaps_and_unused_storage() {
    let mut storage = Aligned::new(15, NativeMessage::ALIGN);
    let msg = NativeMessage::new_in_place(&mut storage, native_message::init::Empty).unwrap();
    assert_eq!(msg.as_bytes(), vec![0; core::mem::size_of_val(msg)]);

    storage.fill(core::mem::MaybeUninit::uninit());
    let msg = NativeMessage::new_in_place(&mut storage, native_message::init::Value(42u32)).unwrap();
    let offset = NativeMessage::ALIGN;
    let bytes = msg.as_bytes();
    assert_eq!(bytes[0], 1);
    assert!(bytes[1..offset].iter().all(|&b| b == 0));
    assert_eq!(&bytes[offset..offset + 4], &42u32.to_ne_bytes());
    assert!(bytes[offset + 4..].iter().all(|&b| b == 0));
}

#[flat(sized = false, as_bytes = true, unaligned = true, portable = true)]
struct Frame {
    tag: u8,
    payload: FlatVec<u8, u8>,
}

#[test]
fn independent_properties_imply_wire_for_unsized_types() {
    fn decode<T: Wire + ?Sized>(bytes: &mut [u8]) -> &mut T {
        T::from_mut_bytes(bytes).unwrap()
    }
    let mut bytes = [1, 1, 2, 0];
    let frame = decode::<Frame>(&mut bytes);
    frame.payload.push(3).unwrap();
    assert_eq!(frame.as_bytes(), [1, 2, 2, 3]);
}

#[test]
fn native_struct_initializers_follow_padded_field_offsets() {
    use core::mem::offset_of;

    #[flat]
    struct Padded {
        code: u8,
        count: u32,
        ready: Bool,
    }

    #[flat]
    struct Envelope<T> {
        id: u8,
        payload: T,
    }

    type Record = Envelope<Padded>;
    let mut storage = Aligned::new(Record::MIN_SIZE, Record::ALIGN);
    let init = envelope::Init {
        id: 7u8,
        payload: padded::Init {
            code: 9u8,
            count: from_fn::<u32>(|bytes| {
                bytes.copy_from_slice(&42u32.to_ne_bytes());
                Ok(())
            }),
            ready: Bool::True,
        },
    };
    let record = Record::new_in_place(&mut storage, init).unwrap();
    assert_eq!((record.id, record.payload.code, record.payload.count), (7, 9, 42));
    // SAFETY: Successful emplacement initialized all fields. Padding may be uninitialized.
    let record = unsafe { Record::from_uninit_bytes(&storage) }.unwrap();
    assert_eq!(record.payload.ready, Bool::True);

    let invalid = envelope::Init {
        id: 7u8,
        payload: padded::Init {
            code: 9u8,
            count: 42u32,
            ready: from_fn::<Bool>(|bytes| {
                bytes[0] = 2;
                Ok(())
            }),
        },
    };
    let err = Record::new_in_place(&mut storage, invalid).err().unwrap();
    assert_eq!(err.kind, ErrorKind::InvalidData);
    assert_eq!(err.pos, offset_of!(Record, payload) + offset_of!(Padded, ready));
}

mod sized_wire_structs {
    use super::*;

    #[flat(wire = true)]
    enum Message {
        Empty,
        Value(Bool),
        Data([u8; 3]),
    }

    #[flat(wire = true)]
    struct Packet {
        id: u8,
        message: Message,
    }

    #[flat(wire = true)]
    struct Frame<T: Wire, const N: usize>([u8; N], T);

    #[test]
    fn nested_fields_accept_values_and_emplacers() {
        let empty = Packet::from_init(packet::Init {
            id: 1u8,
            message: message::init::Empty,
        })
        .unwrap();
        assert_eq!(empty.as_bytes(), [1, 0, 0, 0, 0]);

        let mut bytes = [0xff; 6];
        let packet: &mut Packet = packet::Init {
            id: 2u8,
            message: message::init::Value(Bool::True),
        }
        .emplace_bytes(&mut bytes)
        .unwrap();
        assert_eq!(packet.as_bytes(), [2, 1, 1, 0, 0]);
        let message::Mut::Value(flag) = packet.message.view_mut() else {
            panic!("expected Value");
        };
        *flag = Bool::False;
        assert_eq!(bytes, [2, 1, 0, 0, 0, 0xff]);

        let data = Message::from_init(message::init::Data([3u8, 4, 5])).unwrap();
        *Packet::from_mut_bytes(&mut bytes).unwrap() = Packet::from_init(packet::Init { id: 2u8, message: data }).unwrap();
        assert_eq!(Packet::from_bytes(&bytes).unwrap().used_bytes(), [2, 2, 3, 4, 5]);
    }

    #[test]
    fn generic_tuple_frame_preserves_suffix_and_reports_nested_offset() {
        type Header = Frame<Packet, 2>;
        let mut bytes = [0xff; 9];
        let init = frame::Init(
            [6u8, 7],
            packet::Init {
                id: 3u8,
                message: message::init::Empty,
            },
        );
        let frame = Header::new_in_place_bytes(&mut bytes, init).unwrap();
        assert_eq!(frame.used_bytes(), [6, 7, 3, 0, 0, 0, 0]);
        assert_eq!(&bytes[7..], [0xff; 2]);

        let invalid = from_fn::<Bool>(|field| {
            field[0] = 2;
            Ok(())
        });
        let init = frame::Init(
            [8u8, 9],
            packet::Init {
                id: 4u8,
                message: message::init::Value(invalid),
            },
        );
        let err = Header::new_in_place_bytes(&mut bytes, init).err().unwrap();
        assert_eq!((err.kind, err.pos), (ErrorKind::InvalidData, 4));
        assert_eq!(&bytes[7..], [0xff; 2]);
    }

    #[test]
    fn unit_initializer_leaves_destination_untouched() {
        #[flat(wire = true)]
        struct Empty;

        assert!(Empty::from_init(empty::Init).unwrap().as_bytes().is_empty());
        let mut bytes = [0xff; 2];
        Empty::new_in_place_bytes(&mut bytes, empty::Init).unwrap();
        assert_eq!(bytes, [0xff; 2]);
    }
}

#[test]
fn generic_from_init_coexists_with_an_inherent_constructor() {
    #[flat]
    struct Flag(Bool);

    impl Flag {
        fn new() -> Self {
            Self(Bool::False)
        }
    }

    fn build<T: Flat>(init: impl Emplacer<T>) -> Result<T, flatty::Error> {
        T::from_init(init)
    }

    assert_eq!(Flag::new().0, Bool::False);
    assert_eq!(build::<Flag>(flag::Init(Bool::True)).unwrap().0, Bool::True);
    let invalid = from_fn::<Bool>(|bytes| {
        bytes[0] = 2;
        Ok(())
    });
    assert_eq!(build::<Bool>(invalid).unwrap_err().kind, ErrorKind::InvalidData);
}

#[test]
fn initializer_self_paths_refer_to_the_declaring_type() {
    trait Select {
        type Value: Flat;
    }

    #[flat]
    struct Wrapper<T>(<Self as Select>::Value, T)
    where
        T: Flat;

    impl<T: Flat> Select for Wrapper<T> {
        type Value = u8;
    }

    impl<A, B> Select for wrapper::Init<A, B> {
        type Value = ();
    }

    let wrapped = Wrapper::<u16>::from_init(wrapper::Init(5u8, 7u16)).unwrap();
    assert_eq!((wrapped.0, wrapped.1), (5, 7));
}
