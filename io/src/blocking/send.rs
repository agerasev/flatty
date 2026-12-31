#[cfg(feature = "io")]
use crate::IoBuffer;
use crate::SendError;
use core::{
    marker::PhantomData,
    ops::{Deref, DerefMut},
};
use flatty::{self, prelude::*, Emplacer};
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

    /// Send exactly `count` bytes from buffer.
    /// Remaining bytes are discarded.
    fn write_all(&mut self, count: usize) -> Result<(), Self::Error>;
}

/// Sends portable messages directly from an initialized byte buffer.
///
/// ```compile_fail
/// #[flatty::flat]
/// struct Padded { a: u8, b: u16 }
///
/// fn send<B: flatty_io::WriteBuffer>(buffer: B) {
///     let _ = flatty_io::Sender::<Padded, B>::new(buffer);
/// }
/// ```
pub struct Sender<M: Portable + ?Sized, B: WriteBuffer> {
    pub(crate) buffer: B,
    _ghost: PhantomData<M>,
}

impl<M: Portable + ?Sized, B: WriteBuffer> Sender<M, B> {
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
impl<M: Portable + ?Sized, P: Write> IoSender<M, P> {
    pub fn io(pipe: P, max_msg_len: usize) -> Self {
        Self::new(IoBuffer::new(pipe, 2 * max_msg_len.max(M::MIN_SIZE), M::ALIGN))
    }
}

impl<M: Portable + ?Sized, B: WriteBuffer> Sender<M, B> {
    pub fn alloc(&mut self) -> Result<UninitSendGuard<'_, M, B>, SendError<B::Error>> {
        self.buffer.alloc()?;
        Ok(UninitSendGuard::new(&mut self.buffer))
    }
}

impl<M: Portable + ?Sized, B: WriteBuffer> SendGuard<'_, M, B> {
    pub fn send(self) -> Result<(), SendError<B::Error>> {
        let size = self.size();
        self.buffer.write_all(size)
    }
}

pub struct SendGuard<'a, M: Portable + ?Sized, B: WriteBuffer + 'a, const INIT: bool = true> {
    pub(crate) buffer: &'a mut B,
    _ghost: PhantomData<M>,
}

/// A guard whose bytes are initialized but may not yet contain a valid message.
pub type UninitSendGuard<'a, M, B> = SendGuard<'a, M, B, false>;

impl<'a, M: Portable + ?Sized, B: WriteBuffer + 'a> UninitSendGuard<'a, M, B> {
    pub(crate) fn new(buffer: &'a mut B) -> Self {
        Self {
            buffer,
            _ghost: PhantomData,
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.buffer
    }
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        self.buffer
    }

    /// # Safety
    ///
    /// The buffer must be aligned, large enough, and contain a valid `M`.
    pub unsafe fn assume_init(self) -> SendGuard<'a, M, B> {
        SendGuard {
            buffer: self.buffer,
            _ghost: PhantomData,
        }
    }

    pub fn new_in_place(self, emplacer: impl Emplacer<M>) -> Result<SendGuard<'a, M, B>, flatty::Error> {
        M::new_in_place_bytes(self.buffer, emplacer)?;
        Ok(unsafe { self.assume_init() })
    }
}

impl<'a, M: Portable + FlatDefault + ?Sized, B: WriteBuffer + 'a> UninitSendGuard<'a, M, B> {
    pub fn default_in_place(self) -> Result<SendGuard<'a, M, B>, flatty::Error> {
        self.new_in_place(M::default_emplacer())
    }
}

impl<'a, M: Portable + ?Sized, B: WriteBuffer + 'a> Deref for SendGuard<'a, M, B> {
    type Target = M;
    fn deref(&self) -> &M {
        unsafe { M::from_bytes_unchecked(self.buffer) }
    }
}

impl<'a, M: Portable + ?Sized, B: WriteBuffer + 'a> DerefMut for SendGuard<'a, M, B> {
    fn deref_mut(&mut self) -> &mut M {
        unsafe { M::from_mut_bytes_unchecked(self.buffer) }
    }
}
