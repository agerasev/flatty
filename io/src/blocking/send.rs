#[cfg(feature = "io")]
use crate::IoBuffer;
use crate::SendError;
use core::{marker::PhantomData, ops::DerefMut};
use flatty_base::traits::Wire;
#[cfg(feature = "io")]
use std::io::Write;

/// A buffer of initialized bytes for constructing and sending messages.
///
/// # Safety
///
/// After allocation, while a send guard borrows the buffer, repeated
/// `Deref` and `DerefMut` calls must expose the same slice (address and
/// length). Its contents may change only through the returned mutable slice.
/// The guard relies on this to access the message without revalidating it.
pub unsafe trait WriteBuffer: DerefMut<Target = [u8]> {
    type Error;

    /// Allocate some fixed amount of bytes in the buffer.
    fn alloc(&mut self) -> Result<(), Self::Error>;

    /// Send a frame of exactly `count` bytes. Reject empty frames.
    /// Remaining bytes are discarded.
    fn write_all(&mut self, count: usize) -> Result<(), Self::Error>;
}

/// Sends [`Wire`] messages directly from an initialized byte buffer.
///
/// ```compile_fail
/// fn send<B: flatty_io::WriteBuffer>(buffer: B) {
///     // A native integer implements AsBytes, but its byte order can vary.
///     let _ = flatty_io::Sender::<u32, B>::new(buffer);
/// }
/// ```
pub struct Sender<M: Wire + ?Sized, B: WriteBuffer> {
    pub(crate) buffer: B,
    _ghost: PhantomData<M>,
}

impl<M: Wire + ?Sized, B: WriteBuffer> Sender<M, B> {
    pub fn new(buf_send: B) -> Self {
        Self {
            buffer: buf_send,
            _ghost: PhantomData,
        }
    }
}

#[cfg(feature = "io")]
pub type IoSender<M, P> = Sender<M, IoBuffer<P>>;

#[cfg(feature = "io")]
impl<M: Wire + ?Sized, P: Write> IoSender<M, P> {
    /// Allocate exactly `max_msg_len` bytes for each outgoing message.
    pub fn io(pipe: P, max_msg_len: usize) -> Self {
        Self::new(IoBuffer::new(pipe, max_msg_len, M::ALIGN))
    }
}

impl<M: Wire + ?Sized, B: WriteBuffer> Sender<M, B> {
    pub fn alloc(&mut self) -> Result<UninitSendGuard<'_, M, B>, SendError<B::Error>> {
        self.buffer.alloc()?;
        // SAFETY: WriteBuffer guarantees stable storage after allocation.
        Ok(unsafe { UninitSendGuard::new(&mut self.buffer) })
    }
}

impl<M: Wire + ?Sized, B: WriteBuffer> SendGuard<'_, M, B> {
    pub fn send(self) -> Result<(), SendError<B::Error>> {
        let size = self.size();
        self.buffer.write_all(size)
    }
}

#[doc(hidden)]
pub enum Blocking {}

/// A borrowed outgoing frame.
pub type SendGuard<'a, M, B, const INIT: bool = true> = crate::common::guard::SendGuard<'a, M, B, Blocking, INIT>;

/// A guard whose bytes are initialized but may not yet contain a valid message.
pub type UninitSendGuard<'a, M, B> = SendGuard<'a, M, B, false>;
