pub use crate::common::RecvGuard;
#[cfg(feature = "io")]
use crate::IoBuffer;
use crate::{common::guard::Frame, RecvError};
use core::{marker::PhantomData, ops::Deref};
use flatty_base::traits::Flat;
#[cfg(feature = "io")]
use std::io::Read;

/// A buffer of initialized bytes containing incoming messages.
///
/// # Safety
///
/// During validation and until a receive guard is released, repeated
/// `Deref` calls must expose the same slice (address, length, and contents).
/// The guard relies on this to access the message without revalidating it.
pub unsafe trait ReadBuffer: Deref<Target = [u8]> {
    type Error;

    /// Receive more bytes and put them in the buffer.
    /// Returns the number of received bytes, zero means that channel is closed.
    fn read(&mut self) -> Result<usize, Self::Error>;

    /// Skip first `count` bytes. Remaining bytes *may* be discarded.
    fn skip(&mut self, count: usize);
}

/// Receives self-delimiting flat values. Each frame occupies the message's
/// used bytes rounded up to its alignment. A frame's contents must determine
/// that size independently of any bytes following it.
pub struct Receiver<M: Flat + ?Sized, B: ReadBuffer> {
    pub(crate) buffer: B,
    max_msg_len: usize,
    _ghost: PhantomData<M>,
}

impl<M: Flat + ?Sized, B: ReadBuffer> Receiver<M, B> {
    /// Use the buffer's own storage limit.
    pub fn new(buffer: B) -> Self {
        Self::with_max_msg_len(buffer, usize::MAX)
    }

    /// Reject frames exceeding `max_msg_len`, including alignment padding.
    pub fn with_max_msg_len(buffer: B, max_msg_len: usize) -> Self {
        Self {
            buffer,
            max_msg_len,
            _ghost: PhantomData,
        }
    }
}

#[cfg(feature = "io")]
pub type IoReceiver<M, P> = Receiver<M, IoBuffer<P>>;

#[cfg(feature = "io")]
impl<M: Flat + ?Sized, P: Read> IoReceiver<M, P> {
    pub fn io(pipe: P, max_msg_len: usize) -> Self {
        Self::with_max_msg_len(IoBuffer::new(pipe, max_msg_len, M::ALIGN), max_msg_len)
    }
}

impl<M: Flat + ?Sized, B: ReadBuffer> Receiver<M, B> {
    pub fn recv(&mut self) -> Result<RecvGuard<'_, M, B>, RecvError<B::Error>> {
        loop {
            if let Some(frame) = Frame::<M>::parse(&self.buffer, self.max_msg_len)? {
                // SAFETY: ReadBuffer guarantees stable storage until skip.
                return Ok(unsafe { frame.borrow(&mut self.buffer, B::skip) });
            }
            if self.buffer.read().map_err(RecvError::Read)? == 0 {
                return Err(if self.buffer.is_empty() {
                    RecvError::Closed
                } else {
                    RecvError::Truncated
                });
            }
        }
    }
}
