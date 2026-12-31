use flatty::{
    prelude::*,
    wire::{be, le, Bool},
};
use flatty_repr::WireRepr;

fn round_trip<T: WireRepr>(value: T, expected: &[u8]) -> T {
    let wire = value.into_wire();
    assert_eq!(wire.used_bytes(), expected);
    T::from_wire(wire)
}

#[derive(WireRepr, Debug, PartialEq)]
pub struct Reading {
    pub id: u32,
    active: bool,
    voltage: f32,
    // Preserve an explicitly chosen order, including inside arrays.
    pub samples: [be::I16; 2],
}

#[derive(WireRepr, Debug, PartialEq)]
#[wire(name = "Packet")]
pub enum Message {
    Idle,
    Data(Reading),
    Set { values: [[i16; 2]; 2] },
}

#[test]
fn separate_companions_preserve_explicit_endianness_and_initialize_reserves() {
    let reading = Reading {
        id: 0x1234,
        active: true,
        voltage: 1.0,
        samples: [0x1234i16.into(), (-2i16).into()],
    };
    let encoded = WireReading::from(reading);
    let _: le::U32 = encoded.id;
    let _: [be::I16; 2] = encoded.samples;
    let _: Bool = encoded.active;
    let data = round_trip(
        Message::Data(encoded.into()),
        &[1, 0x34, 0x12, 0, 0, 1, 0, 0, 0x80, 0x3f, 0x12, 0x34, 0xff, 0xfe],
    );
    assert_eq!(data, Message::Data(encoded.into()));
    let wire = Packet::from(Message::Set {
        values: [[1, -2], [3, 4]],
    });
    assert_eq!(wire.used_bytes(), &[2, 1, 0, 0xfe, 0xff, 3, 0, 4, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        Message::from(wire),
        Message::Set {
            values: [[1, -2], [3, 4]]
        }
    );
    assert_eq!(Packet::from(Message::Idle).as_bytes(), [0; 14]);
    let mut invalid = [0; 14];
    invalid[0] = 1;
    invalid[5] = 2;
    assert_eq!(Packet::validate(&invalid).unwrap_err().pos, 5);
}

#[derive(WireRepr)]
struct Envelope<T, const N: usize>(u16, [T; N]);

#[derive(WireRepr)]
enum Choice<T> {
    A(T),
    B { payload: T },
}

#[test]
fn generic_non_copy_native_values_and_wire_identity() {
    type Example = Envelope<Choice<Message>, 1>;
    let value = Envelope(7, [Choice::B { payload: Message::Idle }]);
    let mut bytes = [0; 17];
    bytes[0] = 7;
    bytes[2] = 1;
    let Envelope(id, [Choice::B { payload }]) = round_trip::<Example>(value, &bytes) else {
        panic!()
    };
    assert_eq!(id, 7);
    assert_eq!(payload, Message::Idle);
    let word = be::U32::from(0x10203040);
    assert_eq!(round_trip(word, &[0x10, 0x20, 0x30, 0x40]), word);
}

#[test]
fn fieldless_enum_and_empty_struct() {
    #[derive(WireRepr)]
    enum Direction {
        Up,
        Down,
    }
    #[derive(WireRepr)]
    struct Empty;
    assert!(matches!(round_trip(Direction::Down, &[1]), Direction::Down));
    assert!(matches!(round_trip(Direction::Up, &[0]), Direction::Up));
    let Empty = round_trip(Empty, &[]);
}

#[test]
fn aliases_and_generic_arrays_use_little_endian() {
    type Word = u16;
    type Pair = [Word; 2];
    #[derive(WireRepr)]
    struct Header(Word, Pair);

    let pair: Pair = [0x1234, 0x5678];
    let bytes = [1, 0, 0x34, 0x12, 0x78, 0x56];
    let Header(id, values) = round_trip(Header(1, pair), &bytes);
    assert_eq!((id, values), (1, pair));
    let Envelope(id, [values]) = round_trip(Envelope::<Pair, 1>(1, [pair]), &bytes);
    assert_eq!((id, values), (1, pair));
}

#[test]
fn a_shadowed_primitive_name_keeps_its_explicit_byte_order() {
    #[allow(non_camel_case_types)]
    type u16 = be::U16;
    #[derive(WireRepr)]
    struct Field(u16);

    let word = be::U16::from(0x1234);
    let Field(decoded) = round_trip(Field(word), &[0x12, 0x34]);
    assert_eq!(decoded, word);
}

#[test]
fn generated_conversions_use_the_field_trait_without_requiring_from() {
    struct Inverted(u8);
    impl WireRepr for Inverted {
        type Repr = u8;
        fn into_wire(self) -> u8 {
            !self.0
        }
        fn from_wire(value: u8) -> Self {
            Self(!value)
        }
    }

    let wire = WireChoice::from(Choice::A(Inverted(0xf0)));
    assert_eq!(wire.used_bytes(), [0, 0x0f]);
    assert!(matches!(Choice::from(wire), Choice::A(Inverted(0xf0))));
}

#[test]
fn nested_wire_companion_keeps_inactive_payload_bytes() {
    let mut frame = [0xa5; 16];
    // A little-endian envelope ID followed by an Idle tag and nonzero reserve.
    frame[..3].copy_from_slice(&[7, 0, 0]);
    let packet = *Packet::from_bytes_exact(&frame[2..]).unwrap();
    let identity: Packet = packet.into_wire();
    let Envelope(_, [decoded]) = round_trip(Envelope(7, [identity]), &frame);
    assert_eq!(decoded.as_bytes(), &frame[2..]);
    assert_eq!(Message::from(decoded), Message::Idle);
}

#[test]
fn custom_generic_wire_type_can_represent_itself() {
    #[flatty::flat(wire = true)]
    #[derive(flatty_repr::WireRepr, Clone, Copy)]
    #[wire(identity)]
    struct Passthrough<T: Wire>(T);

    let word = be::U16::from(0x1234);
    let value = Passthrough(word);
    let _: Passthrough<be::U16> = value.into_wire();
    let Envelope(_, [Passthrough(decoded)]) = round_trip(Envelope(7, [value]), &[7, 0, 0x12, 0x34]);
    assert_eq!(decoded, word);
}
