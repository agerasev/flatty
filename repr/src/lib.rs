//! Conversions between ordinary Rust values and their default wire representations.
//!
//! Add both `flatty` and `flatty-repr` to your dependencies. A single import
//! brings the trait and the derive macro into scope. Neither requires allocation.
//!
//! ```
//! use flatty::Wire;
//! use flatty_repr::WireRepr;
//!
//! #[derive(WireRepr)]
//! struct Reading { id: u16, active: bool }
//!
//! #[derive(WireRepr)]
//! #[wire(name = "Packet")]
//! enum Command { Stop, Start(Reading) }
//!
//! fn encode<T: WireRepr>(value: T) -> T::Repr { value.into_wire() }
//! let packet = encode(Command::Start(Reading { id: 0x1234, active: true }));
//! assert_eq!(packet.used_bytes(), [1, 0x34, 0x12, 1]);
//! let packet = Packet::from_bytes_exact(&[0, 0, 0, 0]).unwrap();
//! assert!(matches!(Command::from(*packet), Command::Stop));
//! ```
//!
//! The companion has the original visibility and defaults to `Wire` followed
//! by the original name, such as `WireReading`. Enum tags are consecutive
//! bytes starting at zero. Short variants zero the rest of the payload.
//! The derive leaves the original layout unchanged.
//!
//! ```compile_fail
//! use flatty::AsBytes;
//! #[derive(flatty_repr::WireRepr)]
//! enum Command { Stop, Start(u8) }
//! let _ = Command::Stop.as_bytes();
//! ```
//!
//! # Field types
//!
//! Each field must implement [`WireRepr`] with a `Copy` representation.
//! The field itself can be non-`Copy`. The same rules apply to aliases,
//! generic arguments and nested messages.
//!
//! * Fixed-width integers and floats use little endian. Single-byte integers
//!   stay unchanged and `bool` becomes [`flatty::wire::Bool`].
//! * Explicit wire numbers and booleans keep their representation, including
//!   any big-endian byte order.
//! * Arrays convert each element recursively.
//!
//! ```
//! use flatty::Wire;
//! use flatty_repr::WireRepr;
//!
//! type Samples = [u16; 2];
//! #[derive(WireRepr)]
//! struct Packet<T>(T);
//!
//! let wire = Packet::<Samples>([1, 0x2345]).into_wire();
//! assert_eq!(wire.used_bytes(), [1, 0, 0x45, 0x23]);
//! assert_eq!(Packet::from_wire(wire).0, [1, 0x2345]);
//! ```
//!
//! Choose a fixed width for platform-dependent integers.
//!
//! ```compile_fail
//! #[derive(flatty_repr::WireRepr)]
//! struct Count(usize);
//! ```
//!
//! ```compile_fail
//! #[derive(flatty_repr::WireRepr)]
//! enum Command { Stop = 1, Start = 2 }
//! ```
//!
//! Specify byte order in the field type. Wire options belong on the enclosing type.
//!
//! ```compile_fail
//! #[derive(flatty_repr::WireRepr)]
//! struct Reading(#[wire(big_endian)] u16);
//! ```
//!
//! # Using a wire type directly
//!
//! Generated companions already represent themselves. For a custom sized
//! [`Wire`] type, derive `WireRepr` with `#[wire(identity)]`. This preserves
//! every byte and requires no conversion traits on its individual fields.
//!
//! ```
//! use flatty::{Wire, wire::be};
//! use flatty_repr::WireRepr;
//!
//! #[flatty::flat(wire = true)]
//! #[derive(WireRepr)]
//! #[wire(identity)]
//! struct Register(be::U16);
//!
//! let wire: Register = Register(0x1234u16.into()).into_wire();
//! assert_eq!(wire.used_bytes(), [0x12, 0x34]);
//! ```
//!
//! The type itself must implement [`Wire`].
//!
//! ```compile_fail
//! #[flatty::flat]
//! #[derive(flatty_repr::WireRepr)]
//! #[wire(identity)]
//! struct Native(u16);
//! ```
//!
//! Identity conversion produces no companion to name.
//!
//! ```compile_fail
//! #[flatty::flat(wire = true)]
//! #[derive(flatty_repr::WireRepr)]
//! #[wire(identity, name = "Packet")]
//! struct Tag(u8);
//! ```
#![no_std]

use core::marker::PhantomData;
use flatty::{
    wire::{le, Bool, Float, Int},
    Wire,
};
pub use flatty_macros::WireRepr;

/// A sized value with a default, lossless wire representation.
///
/// Use these methods in generic code, including for arrays. The derive also
/// implements `From` in both directions for each generated companion.
pub trait WireRepr: Sized {
    /// The fixed-width value stored on the wire.
    type Repr: Wire;

    /// Convert a native value to its wire representation.
    fn into_wire(self) -> Self::Repr;

    /// Recover a native value from a valid wire representation.
    fn from_wire(value: Self::Repr) -> Self;
}

macro_rules! native {
    ($($native:ty => $wire:ty),+ $(,)?) => {$(
        impl WireRepr for $native {
            type Repr = $wire;

            fn into_wire(self) -> Self::Repr {
                self.into()
            }

            fn from_wire(value: Self::Repr) -> Self {
                value.into()
            }
        }
    )+};
}

native! {
    bool => Bool,
    u16 => le::U16,
    i16 => le::I16,
    u32 => le::U32,
    i32 => le::I32,
    u64 => le::U64,
    i64 => le::I64,
    u128 => le::U128,
    i128 => le::I128,
    f32 => le::F32,
    f64 => le::F64,
}

// A blanket implementation for all Wire types would overlap both the
// native conversions and the element-wise conversion for arrays.
macro_rules! identity {
    () => {
        type Repr = Self;

        fn into_wire(self) -> Self {
            self
        }

        fn from_wire(value: Self) -> Self {
            value
        }
    };
}

impl WireRepr for () {
    identity!();
}
impl WireRepr for u8 {
    identity!();
}
impl WireRepr for i8 {
    identity!();
}
impl WireRepr for Bool {
    identity!();
}
impl<T: ?Sized> WireRepr for PhantomData<T> {
    identity!();
}
impl<const BE: bool, const N: usize, const S: bool> WireRepr for Int<BE, N, S> {
    identity!();
}
impl<const BE: bool, const N: usize> WireRepr for Float<BE, N> {
    identity!();
}

impl<T: WireRepr, const N: usize> WireRepr for [T; N] {
    type Repr = [T::Repr; N];

    fn into_wire(self) -> Self::Repr {
        self.map(T::into_wire)
    }

    fn from_wire(value: Self::Repr) -> Self {
        value.map(T::from_wire)
    }
}
