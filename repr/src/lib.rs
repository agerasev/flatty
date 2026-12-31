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
//! fn encode<T: WireRepr>(value: T) -> T::Repr { value.into() }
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
//! * Directly named fixed-width integers and floats use little endian.
//!   The single-byte integers stay unchanged and `bool` becomes [`flatty::wire::Bool`].
//! * Arrays convert each element recursively.
//! * Other fields use [`WireRepr::Repr`], which must be `Copy` for generated
//!   companions. This includes nested messages and generic fields. Sized
//!   [`Wire`] values already represent themselves, including explicitly
//!   big-endian fields.
//!
//! Primitive field mapping is syntactic. In aliases and generic arguments,
//! use a wire type such as [`flatty::wire::le::U32`] or a derived newtype.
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
//! ```compile_fail,E0308
//! #[allow(non_camel_case_types)]
//! type u16 = flatty::wire::be::U16;
//! #[derive(flatty_repr::WireRepr)]
//! struct Shadow(u16);
//! ```
#![no_std]

use flatty::Wire;
pub use flatty_macros::WireRepr;

/// A sized value with a default, lossless wire representation.
pub trait WireRepr: Sized {
    /// Convert with `From` in either direction. A sized wire value is its own representation.
    type Repr: Wire + From<Self> + Into<Self>;
}

impl<T: Wire> WireRepr for T {
    type Repr = T;
}
