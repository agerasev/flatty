#![allow(dead_code)]

use flatty::{
    emplacer::from_fn,
    error::ErrorKind,
    flat,
    wire::{le, Bool},
    Emplacer, FlatVec,
};

#[flat(wire = true, default = true)]
struct WireStruct {
    a: u8,
    b: le::U16,
    c: le::U32,
    d: [le::U64; 4],
}

#[flat(wire = true)]
enum WireEnum {
    B(le::F32, WireStruct),
    C(WireStruct, le::F32),
}

#[flat(wire = true)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Message<T> {
    #[default]
    Empty,
    Value(T),
    Toggle {
        port: u8,
        enabled: Bool,
    },
}

#[flat(sized = false, wire = true, default = true)]
struct WireUnsizedStruct {
    a: le::U16,
    b: FlatVec<le::U32, le::U16>,
}

#[flat(sized = false, wire = true, default = true)]
enum WireUnsizedEnum {
    #[default]
    A,
    B(le::F32, WireStruct),
    C(WireUnsizedStruct),
}

#[test]
fn sized_variants_fill_their_representation() {
    use flatty::prelude::*;

    let value = WireEnum::from_init(wire_enum::init::B(le::F32::from(1.0), WireStruct::default())).unwrap();
    assert!(matches!(value, WireEnum::B(..)));
    let mut bytes = value.as_bytes().to_vec();
    assert_eq!(bytes[0], 0);
    let replacement = WireEnum::C(WireStruct::default(), le::F32::from(0.0));
    *WireEnum::from_mut_bytes(&mut bytes).unwrap() = replacement;
    assert_eq!(bytes[0], 1);
    assert!(bytes[1..].iter().all(|&b| b == 0));
}

#[test]
fn single_generic_variant_supports_native_patterns_and_views() {
    use flatty::prelude::*;

    #[flat(wire = true, default = true)]
    enum Single<T> {
        #[default]
        Value(T),
    }

    let mut msg = Single::<u8>::default();
    assert!(matches!(msg, Single::Value(0)));
    let single::Mut::Value(value) = msg.view_mut();
    *value = 7;
    assert_eq!(msg.used_bytes(), [0, 7]);
    let msg = Single::<u8>::from_init(single::init::Value(9u8)).unwrap();
    assert!(matches!(msg.view(), single::Ref::Value(9)));
    assert_eq!(msg.tag(), single::Tag::Value);
}

#[test]
fn reordered_generic_fields_keep_native_constructors_and_borrowed_views() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    enum Packet<T> {
        Data(T, u8),
        Reply { port: u8, data: T },
    }

    let mut bytes = [0xff; 5];
    let msg = Packet::<[u8; 2]>::new_in_place_bytes(&mut bytes, packet::init::Data([1u8, 2], 3u8)).unwrap();
    assert!(matches!(msg, Packet::Data([1, 2], 3)));
    let view: <Packet<[u8; 2]> as FlatEnum>::Ref<'_> = msg.view();
    assert!(matches!(view, packet::Ref::Data([1, 2], 3)));
    *msg = Packet::Reply { port: 4, data: [5, 6] };
    assert_eq!(msg.tag(), packet::Tag::Reply);
    let view: <Packet<[u8; 2]> as FlatEnum>::Mut<'_> = msg.view_mut();
    let packet::Mut::Reply { port, data } = view else {
        panic!("expected Reply")
    };
    *port = 7;
    data[1] = 8;
    assert_eq!(bytes, [1, 7, 5, 8, 0xff]);
}

#[test]
fn explicit_native_layout_check_allows_different_payload_types_with_views() {
    use flatty::prelude::*;

    #[flat(as_bytes = true, portable = true, unaligned = true)]
    enum Word {
        Number(le::U16),
        Pair(u8, u8),
    }

    let mut word = Word::from_init(word::init::Number(le::U16::from(0x0201))).unwrap();
    assert_eq!(word.used_bytes(), [0, 1, 2]);
    assert!(matches!(word.view(), word::Ref::Number(_)));
    word = Word::Pair(3, 4);
    let word::Mut::Pair(_, high) = word.view_mut() else {
        panic!("expected Pair")
    };
    *high = 5;
    assert!(matches!(word, Word::Pair(3, 5)));
    assert_eq!(word.as_bytes(), [1, 3, 5]);
}

#[test]
fn generic_wire_enum_uses_the_largest_payload_for_each_instantiation() {
    use flatty::prelude::*;

    let small = Message::<u8>::from_init(message::init::Value(7u8)).unwrap();
    assert_eq!(small.used_bytes(), [1, 7, 0]);
    assert_eq!(small.tag(), message::Tag::Value);

    type Large = Message<[u8; 4]>;
    let mut bytes = [0xff; 6];
    let msg = Large::new_in_place_bytes(&mut bytes, message::init::Value([1u8, 2, 3, 4])).unwrap();
    assert_eq!(msg.used_bytes(), [1, 1, 2, 3, 4]);
    *msg = Large::from_init(message::init::Toggle {
        port: 8u8,
        enabled: Bool::True,
    })
    .unwrap();
    assert_eq!(msg.as_bytes(), [2, 8, 1, 0, 0]);
    let message::Mut::Toggle { port, enabled } = msg.view_mut() else {
        panic!("expected Toggle");
    };
    *port = 9;
    *enabled = Bool::False;
    assert_eq!(msg.as_bytes(), [2, 9, 0, 0, 0]);
    Large::new_in_place_bytes(&mut bytes, message::init::Empty).unwrap();
    assert_eq!(bytes, [0, 0, 0, 0, 0, 0xff]);
}

#[test]
fn wire_enum_copy_preserves_reserved_bytes_and_validates_only_active_fields() {
    use flatty::prelude::*;

    type Msg = Message<[u8; 4]>;
    let legacy = [2, 7, 1, 0xaa, 0xbb];
    let original = Msg::from_bytes(&legacy).unwrap();
    let copy = *original;
    assert_eq!(
        copy,
        Msg::from_init(message::init::Toggle {
            port: 7u8,
            enabled: Bool::True
        })
        .unwrap()
    );
    assert_eq!(Msg::default().as_bytes(), [0; 5]);
    assert_eq!(copy.as_bytes(), legacy);
    assert!(matches!(
        copy.view(),
        message::Ref::Toggle {
            port: 7,
            enabled: Bool::True
        }
    ));
    Msg::validate(&[0, 7, 2, 0, 0]).unwrap();
    assert_eq!(Msg::validate(&[3; 5]).unwrap_err().kind, ErrorKind::InvalidEnumTag);
    assert_eq!(Msg::validate(&[0; 4]).unwrap_err().kind, ErrorKind::InsufficientSize);
    let err = Msg::validate(&[2, 7, 2, 0, 0]).unwrap_err();
    assert_eq!((err.kind, err.pos), (ErrorKind::InvalidData, 2));
}

#[test]
fn nested_wire_enum_preserves_the_full_inner_payload() {
    use flatty::prelude::*;

    type Nested = Message<Message<Bool>>;
    let mut outer = Nested::from_init(message::init::Value(message::init::Value(Bool::True))).unwrap();
    assert_eq!(outer.as_bytes(), [1, 1, 1, 0]);
    let message::Mut::Value(inner) = outer.view_mut() else {
        panic!("expected Value");
    };
    *inner = Message::from_init(message::init::Empty).unwrap();
    assert_eq!(outer.as_bytes(), [1, 0, 0, 0]);
    let err = Nested::validate(&[1, 1, 2, 0]).unwrap_err();
    assert_eq!((err.kind, err.pos), (ErrorKind::InvalidData, 2));
}

#[test]
fn clone_preserves_initialized_reserve_for_noncopy_payload() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    #[derive(Clone)]
    struct Payload([u8; 3]);

    let bytes = [0, 0x11, 0x22, 0x33];
    let value = Message::<Payload>::from_bytes(&bytes).unwrap().clone();
    assert_eq!(value.as_bytes(), bytes);
}

#[test]
fn generic_native_enum_can_opt_into_a_separate_wire_type() {
    use flatty::prelude::*;

    #[flat(wire_repr = "WireChoice")]
    enum Choice<T> {
        None,
        Some(T),
    }

    let wire = WireChoice::from(Choice::Some([42u8; 3]));
    assert_eq!(wire.as_bytes(), [1, 42, 42, 42]);
    assert!(matches!(Choice::from(wire), Choice::Some([42, 42, 42])));
    let wire = WireChoice::<[u8; 3]>::from(Choice::None);
    assert_eq!(wire.as_bytes(), [0; 4]);
    assert!(matches!(Choice::from(wire), Choice::None));
}

#[test]
fn zero_sized_payload_needs_only_a_tag() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    enum Zero {
        Empty,
        Unit(()),
    }

    let value = Zero::from_init(zero::init::Unit(())).unwrap();
    assert_eq!(value.as_bytes(), [1]);
    assert!(matches!(value.view(), zero::Ref::Unit(())));
}

#[test]
fn restricted_initializers_keep_their_declared_visibility() {
    mod protocol {
        #[flatty::flat(wire = true)]
        pub(super) struct Header {
            pub(super) id: u8,
            flags: u8,
        }

        pub(super) fn header() -> header::Init<u8, u8> {
            header::Init { id: 0, flags: 4 }
        }

        #[flatty::flat(wire = true)]
        pub(super) enum Local {
            Empty,
            Value(u8),
        }

        #[flatty::flat(wire = true)]
        pub(crate) enum Frame<const N: usize> {
            Empty,
            Value([u8; N]),
        }
    }

    use flatty::{AsBytes, FlatEnum, FlatLayout};
    let mut init: protocol::header::Init<_, _> = protocol::header();
    init.id = 3;
    assert_eq!(protocol::Header::from_init(init).unwrap().as_bytes(), [3, 4]);
    let local = protocol::Local::from_init(protocol::local::init::Empty).unwrap();
    assert_eq!(local.as_bytes(), [0; 2]);
    assert_eq!(local.tag(), protocol::local::Tag::Empty);
    assert!(matches!(local.view(), protocol::local::Ref::Empty));
    let frame = protocol::Frame::<4>::from_init(protocol::frame::init::Value([9u8; 4])).unwrap();
    assert_eq!(frame.as_bytes(), [1, 9, 9, 9, 9]);
}

#[test]
fn custom_module_avoids_existing_names_and_accepts_local_payloads() {
    use flatty::prelude::*;

    mod command {
        pub const DEFAULT: u8 = 3;
    }

    #[flat(wire = true)]
    struct CommandInit(u8);

    #[flat(wire = true, module = "custom")]
    enum Command {
        Stop,
        Set(CommandInit),
    }

    let mut msg = Command::from_init(custom::init::Set(command_init::Init(command::DEFAULT))).unwrap();
    assert_eq!(msg.tag(), custom::Tag::Set);
    let custom::Mut::Set(payload) = msg.view_mut() else { panic!() };
    payload.0 += 1;
    assert!(matches!(msg.view(), custom::Ref::Set(CommandInit(4))));
    assert_eq!(msg.as_bytes(), [1, 4]);
}

#[test]
fn generic_views_support_native_and_unsized_enums() {
    use flatty::prelude::*;

    fn inspect<E: FlatEnum + ?Sized>(value: &E) -> (E::Tag, E::Ref<'_>) {
        (value.tag(), value.view())
    }

    fn edit<E: FlatEnum + ?Sized>(value: &mut E) -> E::Mut<'_> {
        value.view_mut()
    }

    #[flat]
    enum Native {
        Value(u8),
    }

    impl Native {
        fn tag(&self) -> u8 {
            7
        }
    }

    let mut value = Native::Value(1);
    assert_eq!(value.tag(), 7);
    let native::Mut::Value(field) = edit(&mut value);
    *field += 1;
    assert!(matches!(inspect(&value), (native::Tag::Value, native::Ref::Value(2))));

    let mut bytes = [0u8; 64];
    let msg = WireUnsizedEnum::default_in_place_bytes(&mut bytes).unwrap();
    assert!(matches!(edit(msg), wire_unsized_enum::Mut::A));
    assert!(matches!(inspect(msg), (wire_unsized_enum::Tag::A, wire_unsized_enum::Ref::A)));
}

#[test]
fn fieldless_wire_and_native_payload_enums_keep_their_variants() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    enum Code {
        Off,
        On,
    }

    #[flat]
    enum Native {
        Empty,
        Value(Code),
    }

    assert_eq!(Code::On.as_bytes(), [1]);
    assert!(matches!(Native::from_bytes(&[1, 0]), Ok(Native::Value(Code::Off))));

    let mut code = Code::from_init(code::init::Off).unwrap();
    assert!(matches!(code.tag(), code::Tag::Off));
    let view: &code::Ref = code.view();
    assert!(matches!(view, code::Ref::Off));
    let view: &mut code::Mut = code.view_mut();
    *view = code::Mut::On;
    assert!(matches!(code, Code::On));
    let mut bytes = [0xff; 2];
    Code::new_in_place_bytes(&mut bytes, code::Init::On).unwrap();
    assert_eq!(bytes, [1, 0xff]);
}

#[test]
fn unsized_variant_initializes_unused_storage() {
    use core::mem::MaybeUninit;
    use flatty::prelude::*;

    let mut bytes = [MaybeUninit::uninit(); 64];
    let msg = WireUnsizedEnum::default_in_place(&mut bytes).unwrap();
    assert_eq!(msg.size(), 1);
    assert_eq!(msg.as_bytes(), &[0; 64]);
    let msg = WireUnsizedEnum::new_in_place(
        &mut bytes,
        wire_unsized_enum::init::B(le::F32::from(0.0), WireStruct::default()),
    )
    .unwrap();
    assert_eq!(msg.as_bytes()[0], 1);
    assert!(msg.as_bytes()[1..].iter().all(|&b| b == 0));
    WireUnsizedEnum::validate(msg.as_bytes()).unwrap();
}

#[test]
fn emplace_into_initialized_bytes() {
    use flatty::FlatEnum;

    let mut bytes = [0xff; 4];
    let vec: &mut FlatVec<u8, u8> = flatty::flat_vec![10, 20].emplace_bytes(&mut bytes).unwrap();
    vec.push(30).unwrap();
    assert_eq!(bytes, [3, 10, 20, 30]);

    let msg = wire_unsized_enum::init::A.emplace_bytes(&mut bytes).unwrap();
    assert!(matches!(msg.view(), wire_unsized_enum::Ref::A));
    assert_eq!(bytes, [0; 4]);
}

#[test]
fn safe_writer_initializes_and_validates_unsized_storage() {
    use core::mem::MaybeUninit;
    use flatty::AsBytes;

    let mut storage = [MaybeUninit::uninit(); 5];
    let init = from_fn::<FlatVec<Bool, u8>>(|bytes| {
        assert_eq!(bytes, [0; 5]);
        bytes[..3].copy_from_slice(&[2, 1, 0]);
        Ok(())
    });
    let vec = init.emplace(&mut storage).unwrap();
    assert_eq!(vec.as_slice(), [Bool::True, Bool::False]);
    assert_eq!(vec.as_bytes(), [2, 1, 0, 0, 0]);
}

#[test]
fn safe_writer_rejects_bad_layout_and_invalid_contents() {
    let mut bytes = [9, 8];
    let too_short = from_fn::<[u8; 3]>(|_| panic!("writer must not run"));
    assert_eq!(
        too_short.emplace_bytes(&mut bytes).unwrap_err().kind,
        ErrorKind::InsufficientSize
    );
    assert_eq!(bytes, [9, 8]);

    let invalid = from_fn::<Bool>(|dst| {
        assert_eq!(dst, [0]);
        dst[0] = 2;
        Ok(())
    });
    assert_eq!(invalid.emplace_bytes(&mut bytes).unwrap_err().kind, ErrorKind::InvalidData);
    assert_eq!(bytes, [2, 8]);
}

#[test]
fn safe_writer_keeps_bytes_initialized_on_error_or_panic() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut bytes = [9; 3];
    let fail = from_fn::<[u8; 2]>(|dst| {
        dst[0] = 42;
        Err(flatty::Error {
            kind: ErrorKind::Other,
            pos: 1,
        })
    });
    let error = fail.emplace_bytes(&mut bytes).unwrap_err();
    assert_eq!((error.kind, error.pos), (ErrorKind::Other, 1));
    assert_eq!(bytes, [42, 0, 9]);

    let result = catch_unwind(AssertUnwindSafe(|| {
        let init = from_fn::<[u8; 3]>(|dst| {
            dst[1] = 7;
            panic!("interrupted write")
        });
        init.emplace_bytes(&mut bytes).unwrap();
    }));
    assert!(result.is_err());
    assert_eq!(bytes, [0, 7, 0]);
}

#[test]
fn helper_names_do_not_conflict_with_enum_variants_or_keywords() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    enum Type {
        Init(u8),
        Tag,
        Ref,
        Mut,
    }

    let mut value = Type::from_init(r#type::init::Init(9u8)).unwrap();
    assert_eq!(value.tag(), r#type::Tag::Init);
    assert!(matches!(value.view_mut(), r#type::Mut::Init(9)));
    assert!(matches!(value.view(), r#type::Ref::Init(9)));
}

#[test]
fn fieldless_aliases_preserve_const_parameters() {
    use flatty::prelude::*;

    #[flat(wire = true)]
    enum Mode<const N: usize> {
        Off,
        On,
    }

    let mut mode = Mode::<3>::from_init(mode::init::Off).unwrap();
    let view: &mode::Ref<3> = mode.view();
    assert!(matches!(view, mode::Ref::<3>::Off));
    *mode.view_mut() = mode::Mut::<3>::On;
    assert_eq!(mode.as_bytes(), [1]);
}
