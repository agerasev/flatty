#[cfg(feature = "io")]
use crate::IoBuffer;
use crate::SendError;
use core::{
    future::{poll_fn, Future},
    pin::Pin,
    task::{Context, Poll},
};
use core::{marker::PhantomData, ops::DerefMut};
use flatty_base::traits::Wire;
#[cfg(feature = "io")]
use futures_io::AsyncWrite;

/// A buffer of initialized bytes for constructing and sending messages.
///
/// # Safety
///
/// After allocation, while a send guard borrows the buffer, repeated
/// `Deref` and `DerefMut` calls must expose the same slice (address and
/// length). Its contents may change only through the returned mutable slice.
/// The guard relies on this to access the message without revalidating it.
pub unsafe trait AsyncWriteBuffer: DerefMut<Target = [u8]> + Unpin {
    type Error;

    /// Allocate some fixed amount of bytes in the buffer.
    fn poll_alloc(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>>;

    /// Allocate some fixed amount of bytes in the buffer.
    fn alloc(&mut self) -> impl Future<Output = Result<(), Self::Error>> + '_ {
        poll_fn(|cx| Pin::new(&mut *self).poll_alloc(cx))
    }

    type WriteAll<'a>: Future<Output = Result<(), Self::Error>>
    where
        Self: 'a;

    /// Send a frame of exactly `count` bytes. Reject empty frames.
    /// Remaining bytes are discarded.
    fn write_all(&mut self, count: usize) -> Self::WriteAll<'_>;
}

/// Sends [`Wire`] messages directly from an initialized byte buffer.
///
/// ```compile_fail
/// #[flatty::flat(portable = true, unaligned = true)]
/// enum Message { Empty, Value(u8) }
///
/// fn send<B: flatty_io::AsyncWriteBuffer>(buffer: B) {
///     // The empty variant leaves a payload byte uninitialized.
///     let _ = flatty_io::AsyncSender::<Message, B>::new(buffer);
/// }
/// ```
pub struct Sender<M: Wire + ?Sized, B: AsyncWriteBuffer> {
    pub(crate) buffer: B,
    _ghost: PhantomData<M>,
}

impl<M: Wire + ?Sized, B: AsyncWriteBuffer> Sender<M, B> {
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
impl<M: Wire + ?Sized, P: AsyncWrite + Unpin> IoSender<M, P> {
    /// Allocate exactly `max_msg_len` bytes for each outgoing message.
    pub fn io(pipe: P, max_msg_len: usize) -> Self {
        Self::new(IoBuffer::new(pipe, max_msg_len, M::ALIGN))
    }
}

impl<M: Wire + ?Sized, B: AsyncWriteBuffer> Sender<M, B> {
    pub async fn alloc(&mut self) -> Result<UninitSendGuard<'_, M, B>, SendError<B::Error>> {
        self.buffer.alloc().await?;
        // SAFETY: AsyncWriteBuffer guarantees stable storage after allocation.
        Ok(unsafe { UninitSendGuard::new(&mut self.buffer) })
    }
}

impl<'a, M: Wire + ?Sized, B: AsyncWriteBuffer> SendGuard<'a, M, B> {
    pub fn send(self) -> B::WriteAll<'a> {
        let size = self.size();
        self.buffer.write_all(size)
    }
}

#[doc(hidden)]
pub enum Async {}

/// A borrowed outgoing frame.
pub type SendGuard<'a, M, B, const INIT: bool = true> = crate::common::guard::SendGuard<'a, M, B, Async, INIT>;

/// A guard whose bytes are initialized but may not yet contain a valid message.
pub type UninitSendGuard<'a, M, B> = SendGuard<'a, M, B, false>;
