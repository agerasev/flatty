#![no_std]

/// Emplacer-related functionality.
pub mod emplacer;
/// Error type.
pub mod error;
/// Primitive types.
mod primitive;
/// Traits for flat types.
pub mod traits;
/// Implementation details shared with the procedural macros.
#[doc(hidden)]
pub mod utils;
