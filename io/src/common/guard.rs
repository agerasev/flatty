use crate::RecvError;
use core::{
    marker::PhantomData,
    mem,
    ops::{Deref, DerefMut},
};
use flatty_base::{
    emplacer::Emplacer,
    error::{Error, ErrorKind},
    traits::{Flat, FlatDefault, Wire},
};

/// A validated message. Dropping this guard consumes exactly one frame.
pub struct RecvGuard<'a, M: Flat + ?Sized, B: Deref<Target = [u8]>> {
    buffer: &'a mut B,
    len: usize,
    skip: fn(&mut B, usize),
    _message: PhantomData<M>,
}

impl<M: Flat + ?Sized, B: Deref<Target = [u8]>> RecvGuard<'_, M, B> {
    /// Release the guard without consuming the frame.
    pub fn retain(self) {
        mem::forget(self);
    }
}

impl<M: Flat + ?Sized, B: Deref<Target = [u8]>> Drop for RecvGuard<'_, M, B> {
    fn drop(&mut self) {
        (self.skip)(self.buffer, self.len);
    }
}

impl<M: Flat + ?Sized, B: Deref<Target = [u8]>> Deref for RecvGuard<'_, M, B> {
    type Target = M;

    fn deref(&self) -> &M {
        // SAFETY: Frame::parse validated the original value. Flat guarantees
        // validity when shortened to the occupied size rounded up to alignment.
        // The buffer exposes the same bytes until this guard is dropped.
        unsafe { M::from_bytes_unchecked(&self.buffer[..self.len]) }
    }
}

/// A length validated for a specific message type. The guard keeps the
/// remaining read-ahead bytes outside the message's storage.
pub(crate) struct Frame<M: Flat + ?Sized> {
    len: usize,
    _message: PhantomData<M>,
}

impl<M: Flat + ?Sized> Frame<M> {
    /// An incomplete frame may need more input, up to the configured limit.
    pub(crate) fn parse<E>(bytes: &[u8], limit: usize) -> Result<Option<Self>, RecvError<E>> {
        if M::MIN_SIZE > limit {
            return Err(RecvError::FrameTooLarge { limit });
        }
        // A read may replace the buffer. Its alignment only matters once
        // there is enough data for a value.
        if bytes.len() < M::MIN_SIZE {
            return Ok(None);
        }
        let bytes = &bytes[..limit.min(bytes.len())];
        let value = match M::from_bytes(bytes) {
            Ok(value) => value,
            Err(e) if e.kind == ErrorKind::InsufficientSize => {
                if bytes.len() == limit {
                    return Err(RecvError::FrameTooLarge { limit });
                }
                return Ok(None);
            }
            Err(e) => return Err(RecvError::Parse(e)),
        };
        let len = value.size().next_multiple_of(M::ALIGN);
        if len == 0 {
            return Err(RecvError::EmptyFrame);
        }
        Ok(Some(Self {
            len,
            _message: PhantomData,
        }))
    }

    /// # Safety
    ///
    /// The buffer must expose the same bytes as during parsing until the guard
    /// releases its borrow.
    pub(crate) unsafe fn borrow<B: Deref<Target = [u8]>>(
        self,
        buffer: &mut B,
        skip: fn(&mut B, usize),
    ) -> RecvGuard<'_, M, B> {
        RecvGuard {
            buffer,
            len: self.len,
            skip,
            _message: PhantomData,
        }
    }
}

/// A borrowed outgoing frame. Each transport provides its own send method.
pub struct SendGuard<'a, M: Wire + ?Sized, B: DerefMut<Target = [u8]>, Mode, const INIT: bool> {
    pub(crate) buffer: &'a mut B,
    _message: PhantomData<(Mode, M)>,
}

impl<'a, M: Wire + ?Sized, B: DerefMut<Target = [u8]>, Mode> SendGuard<'a, M, B, Mode, false> {
    /// # Safety
    ///
    /// The buffer must expose the same storage for the guard's lifetime.
    pub(crate) unsafe fn new(buffer: &'a mut B) -> Self {
        Self {
            buffer,
            _message: PhantomData,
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
    /// The buffer must contain a complete, valid message of type `M`.
    pub unsafe fn assume_init(self) -> SendGuard<'a, M, B, Mode, true> {
        SendGuard {
            buffer: self.buffer,
            _message: PhantomData,
        }
    }

    pub fn new_in_place(self, emplacer: impl Emplacer<M>) -> Result<SendGuard<'a, M, B, Mode, true>, Error> {
        M::new_in_place_bytes(self.buffer, emplacer)?;
        // SAFETY: Successful emplacement guarantees validity at the same address.
        Ok(unsafe { self.assume_init() })
    }
}

impl<'a, M: Wire + FlatDefault + ?Sized, B: DerefMut<Target = [u8]>, Mode> SendGuard<'a, M, B, Mode, false> {
    pub fn default_in_place(self) -> Result<SendGuard<'a, M, B, Mode, true>, Error> {
        self.new_in_place(M::default_emplacer())
    }
}

impl<M: Wire + ?Sized, B: DerefMut<Target = [u8]>, Mode> Deref for SendGuard<'_, M, B, Mode, true> {
    type Target = M;

    fn deref(&self) -> &M {
        // SAFETY: Only a successfully initialized message can be borrowed.
        unsafe { M::from_bytes_unchecked(self.buffer) }
    }
}

impl<M: Wire + ?Sized, B: DerefMut<Target = [u8]>, Mode> DerefMut for SendGuard<'_, M, B, Mode, true> {
    fn deref_mut(&mut self) -> &mut M {
        // SAFETY: As above. Wire also preserves initialization on mutation.
        unsafe { M::from_mut_bytes_unchecked(self.buffer) }
    }
}
