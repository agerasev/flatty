mod error;
pub use error::*;

#[cfg(any(feature = "blocking", feature = "async"))]
pub(crate) mod guard;
#[cfg(any(feature = "blocking", feature = "async"))]
pub use guard::RecvGuard;

#[cfg(feature = "io")]
mod io;
#[cfg(feature = "io")]
pub use io::*;
