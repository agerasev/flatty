use super::{AsyncReadBuffer, AsyncWriteBuffer, IoBuffer};
use core::{
    future::Future,
    pin::Pin,
    task::{ready, Context, Poll},
};
use futures_io::{AsyncRead, AsyncWrite};
use std::io;

/// Schedule a retry without spinning inside the executor on interruptions.
fn retry<T>(cx: &mut Context<'_>, result: io::Result<T>) -> Poll<io::Result<T>> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::Interrupted => {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
        result => Poll::Ready(result),
    }
}

// SAFETY: Dereferencing only borrows the current window of the owned allocation.
unsafe impl<P: AsyncWrite + Unpin> AsyncWriteBuffer for IoBuffer<P> {
    type Error = io::Error;

    fn poll_alloc(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(self.allocate())
    }

    type WriteAll<'a>
        = WriteAll<'a, P>
    where
        P: 'a;

    fn write_all(&mut self, count: usize) -> Self::WriteAll<'_> {
        WriteAll {
            owner: self,
            started: false,
            count,
        }
    }
}

/// Sends and flushes one message. Cancelling after progress makes the
/// underlying stream unusable for further messages.
pub struct WriteAll<'a, P> {
    owner: &'a mut IoBuffer<P>,
    started: bool,
    count: usize,
}

impl<P: AsyncWrite + Unpin> Future for WriteAll<'_, P> {
    type Output = io::Result<()>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if !this.started {
            this.owner.begin_write(this.count)?;
            this.started = true;
        }
        while let Some((pipe, bytes)) = this.owner.next_chunk(this.count) {
            let result = ready!(Pin::new(pipe).poll_write(cx, bytes));
            let n = ready!(retry(cx, result))?;
            this.owner.advance_write(this.count, n)?;
        }
        let result = ready!(Pin::new(&mut this.owner.pipe).poll_flush(cx));
        ready!(retry(cx, result))?;
        this.owner.finish_write();
        Poll::Ready(Ok(()))
    }
}

// SAFETY: Dereferencing only borrows the current window of the owned allocation.
unsafe impl<P: AsyncRead + Unpin> AsyncReadBuffer for IoBuffer<P> {
    type Error = io::Error;

    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<usize>> {
        let (pipe, bytes) = self.read_into()?;
        let result = ready!(Pin::new(pipe).poll_read(cx, bytes));
        let n = ready!(retry(cx, result))?;
        self.advance_read(n);
        Poll::Ready(Ok(n))
    }

    fn skip(&mut self, count: usize) {
        self.consume(count);
    }
}
