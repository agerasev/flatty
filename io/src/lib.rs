//! Send and receive concatenated flat messages without an extra length header.
//!
//! Use a self-delimiting message type. Its occupied size must be positive
//! and determined by the message itself. Receivers accept native flat types
//! when the stream includes their alignment padding. Senders require `Wire`.
//! The I/O adapters bound each frame by `max_msg_len`, including padding.
//!
//! A receive guard borrows just the current frame. Dropping it advances the
//! stream. Call `retain()` to inspect the same message again.
//!
//! ```
//! # #[cfg(all(feature = "io", feature = "blocking"))]
//! # {
//! use flatty::{flat_vec, FlatVec};
//! use flatty_io::{IoReceiver, IoSender};
//!
//! type Message = FlatVec<u8, u8>;
//! let mut stream = Vec::new();
//! let mut tx = IoSender::<Message, _>::io(&mut stream, 16);
//! let frame = tx.alloc().unwrap().new_in_place(flat_vec![1u8, 2]).unwrap();
//! frame.send().unwrap();
//! assert_eq!(stream, [2, 1, 2]);
//!
//! let mut rx = IoReceiver::<Message, _>::io(&stream[..], 16);
//! assert_eq!(rx.recv().unwrap().as_slice(), [1, 2]);
//! # }
//! ```
//!
//! The standard I/O adapters flush each frame. If an error or cancellation
//! interrupts a send after any bytes have been written, start a new stream.
//! Later operations on the original buffer return `BrokenPipe`.
//!
//! The `blocking` and `async` buffer traits support `no_std`. Enable `io`
//! for the standard stream adapters.
#![no_std]

#[cfg(feature = "std")]
extern crate std;

pub mod common;
#[doc(inline)]
pub use common::*;

#[cfg(feature = "blocking")]
pub mod blocking;
#[cfg(all(feature = "blocking", feature = "io"))]
#[doc(inline)]
pub use blocking::{IoReceiver, IoSender};
#[cfg(feature = "blocking")]
#[doc(inline)]
pub use blocking::{ReadBuffer, Receiver, Sender, WriteBuffer};

#[cfg(feature = "async")]
pub mod async_;
#[cfg(feature = "async")]
#[doc(inline)]
pub use async_::{AsyncReadBuffer, AsyncWriteBuffer, Receiver as AsyncReceiver, Sender as AsyncSender};
#[cfg(all(feature = "async", feature = "io"))]
#[doc(inline)]
pub use async_::{IoReceiver as AsyncIoReceiver, IoSender as AsyncIoSender};

#[cfg(all(test, feature = "io", any(feature = "async", feature = "blocking")))]
mod tests;
