pub type SendError<E> = E;

/// An error reading the next message in a stream.
#[derive(Debug)]
pub enum RecvError<E> {
    /// The underlying buffer failed to provide input.
    Read(E),
    /// Message bytes failed validation.
    Parse(flatty_base::error::Error),
    /// A zero-length frame cannot advance the stream.
    EmptyFrame,
    /// The message requires more bytes than the configured maximum.
    FrameTooLarge { limit: usize },
    /// The stream ended in the middle of a message.
    Truncated,
    /// The stream ended at a message boundary.
    Closed,
}
