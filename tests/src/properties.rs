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

#[flat(sized = false, as_bytes = true)]
enum NativeMessage {
    Empty,
    Value(u32),
}

#[test]
fn aligned_enum_initializes_gaps_and_unused_storage() {
    let mut storage = Aligned::new(15, NativeMessage::ALIGN);
    let msg = NativeMessage::new_in_place(&mut storage, NativeMessageInitEmpty).unwrap();
    assert_eq!(msg.as_bytes(), vec![0; core::mem::size_of_val(msg)]);

    storage.fill(core::mem::MaybeUninit::uninit());
    let msg = NativeMessage::new_in_place(&mut storage, NativeMessageInitValue(42u32)).unwrap();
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
