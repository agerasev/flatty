use flatty::{
    prelude::*,
    wire::{be, le, Bool},
};
use flatty_repr::WireRepr;

fn round_trip<T: WireRepr>(value: T, expected: &[u8]) -> T {
    let wire = T::Repr::from(value);
    assert_eq!(wire.used_bytes(), expected);
    wire.into()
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
