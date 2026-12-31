//! Flat message buffers with direct mapping to Rust types without packing/unpacking.
//!
//! # Main traits
//!
//! [`Flat`] values occupy contiguous memory and may have uninitialized padding.
//! [`Portable`] values also have a fully initialized, byte-aligned representation
//! that is independent of the platform.
//!
//! # Validation and byte views
//!
//! [`validate`](traits::FlatValidate::validate) and [`from_bytes`](traits::FlatValidate::from_bytes)
//! accept initialized input for any flat type. A shared reference cannot overwrite
//! the padding. Mutable access to that input and exporting a `&[u8]` require
//! [`Portable`], since assigning a padded value can deinitialize its padding.
//!
//! ```
//! use flatty::{flat, portable::le, prelude::*};
//!
//! #[flat(portable = true)]
//! struct Header { kind: u8, len: le::U16 }
//!
//! let mut buf = [1, 7, 0];
//! let header = Header::from_mut_bytes(&mut buf).unwrap();
//! header.len = le::U16::from(42);
//! assert_eq!(header.as_bytes(), &[1, 42, 0]);
//! ```
//!
//! For general flat values, [`as_uninit_bytes`](traits::FlatUnsized::as_uninit_bytes)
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
//! Even a portable type cannot safely validate unknown initialization.
//!
//! ```compile_fail,E0133
//! use core::mem::MaybeUninit;
//! use flatty::prelude::*;
//! u8::validate_uninit(&[MaybeUninit::uninit()]).unwrap();
//! ```
//!
//! A sized portable enum must use every payload byte in every variant.
//! A dynamically sized enum can instead initialize its unused storage.
//!
//! ```compile_fail
//! #[flatty::flat(portable = true)]
//! enum Message { Empty, Value(u8) }
//! ```
//!
//! # Basic types
//!
//! ## Sized
//!
//! + Unit type (`()`).
//! + Signed and unsigned integers ([`u8`], [`i8`], [`u16`], [`i16`], [`u32`], [`i32`], [`u64`], [`i64`], [`u128`], [`i128`], [`usize`], [`isize`]).
//! + Floating-point numbers ([`f32`], [`f64`]).
//! + Array of some sized flat type ([`[T; N]`](array)` where T: `[`FlatSized`]).
//!
//! ## Unsized
//!
//! + Flat vector ([`FlatVec<T, L = usize>`](FlatVec)).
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
//! Rust doesn't support [DST](https://doc.rust-lang.org/reference/dynamically-sized-types.html) enums yet so for now enum declaration is translated to unsized structure.
//!
//! But it has `as_ref`/`as_mut` methods that returns a native enum that contains references to original enum fields.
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
    traits::{Flat, FlatDefault, FlatSized},
    utils,
};
#[cfg(feature = "alloc")]
pub use flatty_containers::bytes::AlignedBytes;
pub use flatty_containers::{
    flex::{self, flex_vec, FlexVec},
    string::{self, FlatString},
    vec::{self, flat_vec, FlatVec},
    wrap::{FlatWrap, TrustedRef},
};
pub use flatty_macros::flat;
pub use flatty_portable as portable;

pub use portable::Portable;

/// All traits.
pub mod traits {
    pub use flatty_base::traits::*;
}

/// Now it's just an alias to [`traits`].
pub mod prelude {
    pub use super::traits::*;
}
