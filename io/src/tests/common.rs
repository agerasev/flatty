use flatty::{
    flat,
    wire::le::{I32, U16},
    FlatVec,
};

#[flat(sized = false, default = true, wire = true)]
pub enum TestMsg {
    #[default]
    A,
    B(I32),
    C(FlatVec<I32, U16>),
}

pub const MAX_SIZE: usize = 36;

use core::task::Poll;
use std::{io, vec::Vec};

#[derive(Debug)]
pub enum Step {
    Write(usize),
    Error(io::ErrorKind),
    Flush,
    #[cfg(feature = "async")]
    Pending,
}

/// Every unexpected call fails the test, including unwanted retries.
pub struct Writer {
    steps: std::vec::IntoIter<Step>,
    pub output: Vec<u8>,
}

impl Writer {
    pub fn new(steps: impl Into<Vec<Step>>) -> Self {
        Self {
            steps: steps.into().into_iter(),
            output: Vec::new(),
        }
    }

    fn step(&mut self, data: Option<&[u8]>) -> Poll<io::Result<usize>> {
        match self.steps.next().expect("unexpected write or flush") {
            Step::Write(n) => {
                self.output.extend_from_slice(&data.unwrap()[..n]);
                Poll::Ready(Ok(n))
            }
            Step::Error(e) => Poll::Ready(Err(e.into())),
            Step::Flush => {
                assert!(data.is_none());
                Poll::Ready(Ok(0))
            }
            #[cfg(feature = "async")]
            Step::Pending => Poll::Pending,
        }
    }
}

#[cfg(feature = "blocking")]
impl io::Write for Writer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.step(Some(data)) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!(),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.step(None) {
            Poll::Ready(result) => result.map(drop),
            Poll::Pending => panic!(),
        }
    }
}

#[cfg(feature = "async")]
use core::{pin::Pin, task::Context};

#[cfg(feature = "async")]
impl futures_io::AsyncWrite for Writer {
    fn poll_write(mut self: Pin<&mut Self>, _: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        self.step(Some(data))
    }

    fn poll_flush(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.step(None).map_ok(drop)
    }

    fn poll_close(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_flush(cx)
    }
}
