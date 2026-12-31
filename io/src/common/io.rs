use flatty_containers::bytes::Aligned;
#[cfg(any(feature = "blocking", feature = "async"))]
use std::io;
use std::ops::{Deref, DerefMut, Range};

/// An aligned stream buffer shared by the blocking and asynchronous adapters.
///
/// Progress stays with the buffer until the whole message has been flushed.
/// If writing fails or is cancelled after any bytes have been written, reusing
/// this buffer returns `BrokenPipe`. Start a new stream in that case.
#[cfg_attr(not(any(feature = "blocking", feature = "async")), allow(dead_code))]
pub struct IoBuffer<P> {
    pub(crate) pipe: P,
    data: Aligned<u8>,
    window: Range<usize>,
    written: usize,
}

impl<P> IoBuffer<P> {
    pub fn new(pipe: P, capacity: usize, align: usize) -> Self {
        Self {
            pipe,
            data: Aligned::zeroed(capacity, align),
            window: 0..0,
            written: 0,
        }
    }
}

#[cfg(any(feature = "blocking", feature = "async"))]
impl<P> IoBuffer<P> {
    fn check_ready(&self) -> io::Result<()> {
        if self.written == 0 {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "previous send did not finish"))
        }
    }

    pub(crate) fn allocate(&mut self) -> io::Result<()> {
        self.check_ready()?;
        self.window = 0..self.data.len();
        Ok(())
    }

    pub(crate) fn begin_write(&self, count: usize) -> io::Result<()> {
        self.check_ready()?;
        if count == 0 || count > self.window.len() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    pub(crate) fn next_chunk(&mut self, count: usize) -> Option<(&mut P, &[u8])> {
        (self.written < count).then(|| (&mut self.pipe, &self.data[self.window.clone()][self.written..count]))
    }

    pub(crate) fn advance_write(&mut self, count: usize, n: usize) -> io::Result<()> {
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        assert!(n <= count - self.written);
        self.written += n;
        Ok(())
    }

    pub(crate) fn finish_write(&mut self) {
        self.window = 0..0;
        self.written = 0;
    }

    pub(crate) fn read_into(&mut self) -> io::Result<(&mut P, &mut [u8])> {
        self.check_ready()?;
        if self.window.end == self.data.len() {
            if self.window.start == 0 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "frame exceeds buffer capacity"));
            }
            self.data.copy_within(self.window.clone(), 0);
            self.window = 0..self.window.len();
        }
        Ok((&mut self.pipe, &mut self.data[self.window.end..]))
    }

    pub(crate) fn advance_read(&mut self, n: usize) {
        assert!(n <= self.data.len() - self.window.end);
        self.window.end += n;
    }

    pub(crate) fn consume(&mut self, count: usize) {
        assert!(count <= self.window.len());
        self.window.start += count;
        if self.window.is_empty() {
            self.window = 0..0;
        }
    }
}

impl<P> Deref for IoBuffer<P> {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        &self.data[self.window.clone()]
    }
}
impl<P> DerefMut for IoBuffer<P> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.data[self.window.clone()]
    }
}
