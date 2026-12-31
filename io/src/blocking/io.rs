use super::{ReadBuffer, WriteBuffer};
use crate::IoBuffer;
use std::io::{self, Read, Write};

fn retry<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match op() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

// SAFETY: Dereferencing only borrows the current window of the owned allocation.
unsafe impl<P: Write> WriteBuffer for IoBuffer<P> {
    type Error = io::Error;

    fn alloc(&mut self) -> io::Result<()> {
        self.allocate()
    }

    fn write_all(&mut self, count: usize) -> io::Result<()> {
        self.begin_write(count)?;
        while let Some((pipe, bytes)) = self.next_chunk(count) {
            let n = retry(|| pipe.write(bytes))?;
            self.advance_write(count, n)?;
        }
        retry(|| self.pipe.flush())?;
        self.finish_write();
        Ok(())
    }
}

// SAFETY: Dereferencing only borrows the current window of the owned allocation.
unsafe impl<P: Read> ReadBuffer for IoBuffer<P> {
    type Error = io::Error;

    fn read(&mut self) -> io::Result<usize> {
        let (pipe, bytes) = self.read_into()?;
        let n = retry(|| pipe.read(bytes))?;
        self.advance_read(n);
        Ok(n)
    }

    fn skip(&mut self, count: usize) {
        self.consume(count);
    }
}
