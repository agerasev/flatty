//! Flat message buffers with direct mapping to Rust types without packing/unpacking.
//!
//! # Main traits
//!
//! [`Flat`] values occupy contiguous memory and may have uninitialized padding.
//! Three independent traits describe additional guarantees.
//!
//! * [`AsBytes`] means every byte is initialized, including spare capacity.
//! * [`Unaligned`] means the type can be placed at any byte address.
//! * [`Portable`] means the layout and interpretation agree across platforms.
//!
//! Any type with all three automatically implements [`Wire`]. Use
//! `#[flat(wire = true)]` to request all three. For a concrete enum,
//! setting `as_bytes`, `unaligned` and `portable` individually checks the
//! native layout even when the variant field types differ.
//!
//! # Validation and byte views
//!
//! [`validate`](traits::FlatValidate::validate) and [`from_bytes`](traits::FlatValidate::from_bytes)
//! accept initialized input for any flat type. A shared reference cannot overwrite
//! the padding. Mutable access to that input and exporting a `&[u8]` require
//! [`AsBytes`], since assigning a padded value can deinitialize its padding.
//! Native integers implement [`AsBytes`]. Use fixed-endian types from [`wire`]
//! when the same representation must work on every platform.
//!
//! ```
//! use flatty::{flat, prelude::*, wire::le};
//!
//! #[flat(wire = true)]
//! struct Header { kind: u8, len: le::U16 }
//!
//! let mut buf = [1, 7, 0];
//! let header = Header::from_mut_bytes(&mut buf).unwrap();
//! header.len = le::U16::from(42);
//! assert_eq!(header.as_bytes(), &[1, 42, 0]);
//! ```
//!
//! Use [`Wire::from_bytes_exact`] for a frame containing one message.
//! [`Wire::split_prefix`] borrows the first self-delimiting message and
//! returns the remaining input. Both use the value's occupied size.
//!
//! For general flat values, [`as_uninit_bytes`](traits::FlatLayout::as_uninit_bytes)
//! permits copying the whole representation without reading padding as integers.
//!
//! ```
//! use core::mem::MaybeUninit;
//! use flatty::{flat, prelude::*};
//!
//! #[flat]
//! struct Header { kind: u8, len: u16 }
//!
//! let header = Header { kind: 1, len: 7 };
//! let raw: &[MaybeUninit<u8>] = header.as_uninit_bytes();
//! // SAFETY: this is the unchanged storage of a Header, including its padding.
//! unsafe { Header::validate_uninit(raw) }.unwrap();
//! ```
//!
//! A padded value cannot be read as initialized bytes.
//!
//! ```compile_fail
//! use flatty::prelude::*;
//! #[flatty::flat]
//! struct Header { kind: u8, len: u16 }
//! let _ = Header { kind: 1, len: 7 }.as_bytes();
//! ```
//!
//! The reverse conversion could let a typed assignment invalidate a byte slice.
//!
//! ```compile_fail
//! use flatty::prelude::*;
//! #[flatty::flat]
//! struct Header { kind: u8, len: u16 }
//! let mut buf = [0u8; 4];
//! *Header::from_mut_bytes(&mut buf).unwrap() = Header { kind: 1, len: 7 };
//! ```
//!
//! In-place construction of a padded type requires potentially uninitialized storage.
//!
//! ```compile_fail
//! use flatty::prelude::*;
//! #[flatty::flat]
//! struct Header { kind: u8, len: u16 }
//! let mut buf = [0u8; 4];
//! Header::new_in_place(&mut buf, Header { kind: 1, len: 7 }).unwrap();
//! ```
//!
//! The same restriction applies when calling the emplacer directly.
//!
//! ```compile_fail
//! use flatty::Emplacer;
//! #[flatty::flat]
//! struct Header { kind: u8, len: u16 }
//! Header { kind: 1, len: 7 }.emplace_bytes(&mut [0u8; 4]).unwrap();
//! ```
//!
//! Even a [`Wire`] type cannot safely validate unknown initialization.
//!
//! ```compile_fail,E0133
//! use core::mem::MaybeUninit;
//! use flatty::prelude::*;
//! u8::validate_uninit(&[MaybeUninit::uninit()]).unwrap();
//! ```
//!
//! The macro rejects `AsBytes` for layouts with padding.
//!
//! ```compile_fail
//! #[flatty::flat(as_bytes = true)]
//! struct Padded { kind: u8, len: u32 }
//! ```
//!
//! A portable, byte-aligned enum can still have unused bytes. A shared
//! validation succeeds for an empty variant, but exporting its bytes is unsafe.
//!
//! ```compile_fail
//! use flatty::prelude::*;
//! #[flatty::flat(portable = true, unaligned = true)]
//! enum Message { Empty, Value(u8) }
//! let _ = Message::Empty.as_bytes();
//! ```
//!
//! # Initializers and enum views
//!
//! Each [`flat`] struct or enum gets a snake_case module with the same
//! visibility as the type. Use `#[flat(module = "my_report")]` to override
//! its name. Each field of the module's `Init` type takes an [`Emplacer`],
//! which can be a sized flat value or another initializer.
//! For sized types, [`FlatLayout::from_init`] returns an owned value.
//! The same initializer works with [`FlatLayout::new_in_place`].
//! [`Emplacer::size_hint`] estimates the space needed in bytes, including
//! alignment. It can return `None` if the size depends on an iterator.
//! With the `alloc` feature, `FlatOwned::with_capacity(bytes, init)`
//! allocates aligned storage and constructs the value there.
//!
//! ```
//! use flatty::{flat, FlatEnum, FlatLayout};
//! #[flat]
//! enum Status { Idle, Ready(u32) }
//! #[flat]
//! struct Report { id: u8, status: Status }
//!
//! let mut report = Report::from_init(report::Init {
//!     id: 1u8,
//!     status: status::init::Ready(42u32),
//! }).unwrap();
//! assert_eq!(report.status.tag(), status::Tag::Ready);
//! if let status::Mut::Ready(value) = report.status.view_mut() {
//!     *value += 1;
//! }
//! let view: <Status as FlatEnum>::Ref<'_> = report.status.view();
//! assert!(matches!(view, status::Ref::Ready(43)));
//! ```
//!
//! For any `E: FlatEnum`, [`FlatEnum::tag`] returns `E::Tag`, [`FlatEnum::view`]
//! returns `E::Ref<'_>` and [`FlatEnum::view_mut`] returns `E::Mut<'_>`.
//! Payload views contain references to the active variant's fields.
//! For a fieldless enum the view methods borrow the enum directly.
//!
//! Initializer fields keep the visibility of the original struct fields.
//!
//! ```compile_fail,E0451
//! mod protocol {
//!     #[flatty::flat]
//!     pub struct Header { pub kind: u8, reserved: u8 }
//! }
//! let _ = protocol::header::Init { kind: 1u8, reserved: 0u8 };
//! ```
//!
//! Flat values can be copied without running destructors.
//!
//! ```compile_fail,E0119
//! #[flatty::flat]
//! struct Owned(u8);
//! impl Drop for Owned { fn drop(&mut self) {} }
//! ```
//!
//! Unsized enums support formatting, comparisons and hashing through their
//! active fields. They cannot derive traits that require a sized value.
//! Use `default = true` to generate a named `message::DefaultInit` emplacer.
//!
//! ```compile_fail
//! #[flatty::flat(sized = false)]
//! #[derive(Clone, Copy)]
//! enum Message { Data(flatty::FlatVec<u8>) }
//! ```
//!
//! ```compile_fail
//! #[flatty::flat(sized = false)]
//! #[derive(Default)]
//! enum Message { #[default] Empty, Data(flatty::FlatVec<u8>) }
//! ```
//!
//! Generated initializers still require [`AsBytes`] to write into `&mut [u8]`.
//!
//! ```compile_fail
//! use flatty::{flat, Emplacer};
//! #[flat]
//! enum Status { Idle, Ready(u32) }
//! status::init::Idle.emplace_bytes(&mut [0u8; 8]).unwrap();
//! ```
//!
//! # Fixed-width wire enums
//!
//! A sized `#[flat(wire = true)]` enum keeps native variants when all
//! variants declare the same field types with the same counts, in any
//! order. This includes fieldless and single-variant enums. Other shapes
//! use private storage sized for the largest variant. The tag and payload
//! stay initialized even when a shorter variant replaces a longer one.
//!
//! ```
//! use flatty::{flat, prelude::*};
//! #[flat(wire = true)]
//! enum Message<T> { Empty, Value(T) }
//!
//! type Frame = Message<[u8; 3]>;
//! let mut buf = [1, 2, 3, 4];
//! let msg = Frame::from_mut_bytes(&mut buf).unwrap();
//! if let message::Mut::Value(data) = msg.view_mut() {
//!     data[1] = 7;
//! }
//! assert_eq!(msg.as_bytes(), [1, 2, 7, 4]);
//! *msg = Frame::from_init(message::init::Empty).unwrap();
//! assert_eq!(buf, [0; 4]);
//! ```
//!
//! Every field must itself support byte access. A native enum with
//! implicit padding cannot be used as a wire field.
//!
//! ```compile_fail
//! #[flatty::flat(portable = true, unaligned = true)]
//! enum Padded { Empty, Value(u8) }
//! #[flatty::flat(wire = true)]
//! enum Message { Wrapped(Padded) }
//! ```
//!
//! Even code in the declaring module cannot change the tag independently.
//!
//! ```compile_fail
//! use flatty::FlatLayout;
//! #[flatty::flat(wire = true)]
//! enum Message { Empty, Value(u8) }
//! let mut msg = Message::from_init(message::init::Empty).unwrap();
//! msg.storage.tag = message::Tag::Value;
//! ```
//!
//! For ordinary Rust structs and enums, the separate `flatty-repr` crate
//! provides `#[derive(WireRepr)]`. It generates a wire type and conversions
//! while leaving the original type's layout and constructors alone.
//!
//! A native multi-byte number has a target-dependent byte order.
//!
//! ```compile_fail
//! #[flatty::flat(portable = true)]
//! struct Native(u32);
//! ```
//!
//! It can also require alignment greater than one.
//!
//! ```compile_fail
//! #[flatty::flat(unaligned = true)]
//! struct Native(u32);
//! ```
//!
//! # Basic types
//!
//! ## Sized
//!
//! + Unit type (`()`).
//! + Signed and unsigned integers ([`u8`], [`i8`], [`u16`], [`i16`], [`u32`], [`i32`], [`u64`], [`i64`], [`u128`], [`i128`], [`usize`], [`isize`]).
//! + [`bool`], [`char`] and [`core::num::NonZero`] integers with checked representations.
//! + Floating-point numbers ([`f32`], [`f64`]).
//! + Array of some sized flat type ([`[T; N]`](array)` where T: `[`Flat`]).
//!
//! ## Unsized
//!
//! + [`FlatVec`] for sized elements.
//! + [`FlexVec`] for variable-size elements.
//! + [`FlatString`] for UTF-8 text.
//!
//! # User-defined types
//!
//! User can create new composite types by using [`flat`] macro.
//!
//! ## Struct
//!
//! ```rust
//! #[flatty::flat]
//! struct SizedStruct {
//!     a: u8,
//!     b: u16,
//!     c: u32,
//!     d: [u64; 4],
//! }
//! ```
//!
//! ## Enum
//!
//! For enum you may explicitly set the type of tag (default value is [`u8`]).
//!
//! ```rust
//! #[flatty::flat(tag_type = "u32")]
//! enum SizedEnum {
//!     A,
//!     B(u16, u8),
//!     C { a: u8, b: u16 },
//!     D(u32),
//! }
//! ```
//!
//! ## Unsized struct
//!
//! Unsized struct is [DST](https://doc.rust-lang.org/reference/dynamically-sized-types.html). The reference to that structure contains its size.
//!
//! ```rust
//! #[flatty::flat(sized = false)]
//! struct UnsizedStruct {
//!     a: u8,
//!     b: u16,
//!     c: flatty::FlatVec<u64>,
//! }
//! ```
//!
//! ## Unsized enum
//!
//! The macro represents an unsized enum as an unsized struct implementing
//! [`FlatEnum`]. Use `view()` and `view_mut()` to match on the active variant.
//!
//! ```rust
//! #[flatty::flat(sized = false)]
//! enum UnsizedEnum {
//!     A,
//!     B(u8, u16),
//!     C { a: u8, b: flatty::FlatVec<u8, u16> },
//! }
//! ```
//!
#![no_std]

pub use flatty_base::{
    emplacer::{self, Emplacer},
    error::{self, Error},
    traits::{AsBytes, Flat, FlatDefault, FlatEnum, FlatLayout, FlatValidate, Portable, Unaligned, Wire},
    utils,
};
#[cfg(feature = "alloc")]
pub use flatty_containers::{bytes::Aligned, wrap::FlatOwned};
pub use flatty_containers::{
    flex::{self, flex_vec, FlexVec},
    string::{self, FlatString},
    vec::{self, flat_vec, FlatVec},
    wrap::{FlatWrap, TrustedRef},
};
pub use flatty_macros::flat;
pub use flatty_wire as wire;

/// All traits.
pub mod traits {
    pub use flatty_base::traits::*;
}

/// Now it's just an alias to [`traits`].
pub mod prelude {
    pub use super::traits::*;
}
