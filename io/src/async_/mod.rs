// Cargo enables the futures-io traits only when both async and io are
// selected. The dependency itself is an empty no_std crate without io.
#[cfg(not(feature = "io"))]
use futures_io as _;

#[cfg(feature = "io")]
mod io;
mod recv;
mod send;

pub use crate::common::*;

#[cfg(feature = "io")]
pub use io::*;
pub use recv::*;
pub use send::*;
