use super::common::*;
use crate::{Receiver, RecvError, Sender};
use flatty::{vec::FromIterator, wire::le::I32, FlatEnum};
use ringbuf_blocking::{traits::*, BlockingHeapRb};
use std::thread::spawn;

#[test]
fn read_before_checking_empty_buffer_alignment() {
    #[repr(C, align(4))]
    struct Input {
        bytes: [u8; 4],
        ready: bool,
    }

    impl core::ops::Deref for Input {
        type Target = [u8];

        fn deref(&self) -> &[u8] {
            if self.ready {
                &self.bytes
            } else {
                &self.bytes[1..1]
            }
        }
    }

    // SAFETY: Only read and skip change which slice is exposed.
    unsafe impl crate::ReadBuffer for Input {
        type Error = core::convert::Infallible;

        fn read(&mut self) -> Result<usize, Self::Error> {
            self.ready = true;
            Ok(self.bytes.len())
        }

        fn skip(&mut self, count: usize) {
            assert_eq!(count, self.bytes.len());
            self.ready = false;
        }
    }

    let input = || Input {
        bytes: 42u32.to_ne_bytes(),
        ready: false,
    };
    let mut rx = Receiver::<u32, _>::new(input());
    assert_eq!(*rx.recv().unwrap(), 42);
    let mut short = Receiver::<u32, _>::with_max_msg_len(input(), 3);
    assert!(matches!(short.recv(), Err(RecvError::FrameTooLarge { limit: 3 })));
}

#[test]
fn send_only_used_bytes() {
    let mut output = std::vec::Vec::new();
    let mut sender = Sender::<flatty::FlatVec<u8, u8>, _>::io(&mut output, 8);
    let guard = sender.alloc().unwrap();
    assert!(guard.as_bytes().iter().all(|&b| b == 0));
    let mut message = guard.new_in_place(flatty::flat_vec![1u8, 2u8]).unwrap();
    message.push(3).unwrap();
    message.send().unwrap();
    assert_eq!(output, [3, 1, 2, 3]);
}

#[test]
fn receive_padded_message() {
    #[flatty::flat]
    struct Padded {
        a: u8,
        b: u16,
    }

    let input = [1, 0xff, 2, 3];
    let mut receiver = Receiver::<Padded, _>::io(&input[..], input.len());
    let message = receiver.recv().unwrap();
    assert_eq!(message.a, 1);
    assert_eq!(message.b, u16::from_ne_bytes([2, 3]));
}

#[test]
fn unique() {
    let (prod, cons) = BlockingHeapRb::<u8>::new(17).split();
    let (send, recv) = (
        spawn(move || {
            let mut sender = Sender::<TestMsg, _>::io(prod, MAX_SIZE);

            sender.alloc().unwrap().default_in_place().unwrap().send().unwrap();

            sender
                .alloc()
                .unwrap()
                .new_in_place(test_msg::init::B(I32::from(123456)))
                .unwrap()
                .send()
                .unwrap();

            sender
                .alloc()
                .unwrap()
                .new_in_place(test_msg::init::C(FromIterator((0..7).map(I32::from))))
                .unwrap()
                .send()
                .unwrap();
        }),
        spawn(move || {
            let mut receiver = Receiver::<TestMsg, _>::io(cons, MAX_SIZE);

            match receiver.recv().unwrap().view() {
                test_msg::Ref::A => (),
                _ => panic!(),
            }

            match receiver.recv().unwrap().view() {
                test_msg::Ref::B(x) => assert_eq!(i32::from(*x), 123456),
                _ => panic!(),
            }

            match receiver.recv().unwrap().view() {
                test_msg::Ref::C(v) => {
                    assert!(v.iter().copied().map(i32::from).eq(0..7));
                }
                _ => panic!(),
            }

            match receiver.recv().err().unwrap() {
                RecvError::Closed => (),
                other => panic!("{:?}", other),
            }
        }),
    );
    recv.join().unwrap();
    send.join().unwrap();
}

#[test]
fn receives_exact_frames_and_retains_read_ahead() {
    use flatty::{AsBytes, FlatVec};
    let mut rx = Receiver::<FlatVec<u8, u8>, _>::io(&[1, 42, 1, 43][..], 4);
    let first = rx.recv().unwrap();
    assert_eq!(first.as_bytes(), [1, 42]);
    assert_eq!(first.capacity(), 1);
    first.retain();
    assert_eq!(rx.recv().unwrap().as_bytes(), [1, 42]);
    assert_eq!(rx.recv().unwrap().as_bytes(), [1, 43]);
    assert!(matches!(rx.recv(), Err(RecvError::Closed)));
}

#[test]
fn aligned_messages_include_tail_padding() {
    use flatty::{FlatLayout, FlatVec};
    type Message = FlatVec<u8, u16>;
    let stride = 3usize.next_multiple_of(Message::ALIGN);
    let mut bytes = std::vec![0; 2 * stride];
    for (frame, value) in bytes.chunks_mut(stride).zip([42, 43]) {
        frame[..2].copy_from_slice(&1u16.to_ne_bytes());
        frame[2] = value;
    }
    let mut rx = Receiver::<Message, _>::io(&bytes[..], bytes.len());
    for value in [42, 43] {
        let msg = rx.recv().unwrap();
        assert_eq!(msg.as_slice(), [value]);
        assert_eq!(core::mem::size_of_val(&*msg), stride);
    }
}

#[test]
fn frame_limits_and_truncation() {
    use flatty::FlatVec;
    type Message = FlatVec<u8, u8>;
    let mut rx = Receiver::<Message, _>::io(&[2, 1, 2][..], 2);
    assert!(matches!(rx.recv(), Err(RecvError::FrameTooLarge { limit: 2 })));
    let mut rx = Receiver::<Message, _>::io(&[2, 1][..], 3);
    assert!(matches!(rx.recv(), Err(RecvError::Truncated)));
    let mut rx = Receiver::<(), _>::io(&[][..], 1);
    assert!(matches!(rx.recv(), Err(RecvError::EmptyFrame)));

    let mut tx = Sender::<Message, _>::io(std::io::sink(), 2);
    let bytes = tx.alloc().unwrap();
    assert_eq!(bytes.as_bytes().len(), 2);
    assert!(bytes.new_in_place(flatty::flat_vec![1u8, 2]).is_err());
    let mut tx = Sender::<(), _>::io(std::io::sink(), 1);
    let err = tx.alloc().unwrap().new_in_place(()).unwrap().send().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn initial_write_errors_leave_stream_available() {
    use std::io::ErrorKind::*;
    use Step::*;
    let mut writer = Writer::new([
        Error(BrokenPipe),
        Write(0),
        Write(1),
        Error(Interrupted),
        Write(1),
        Error(Interrupted),
        Flush,
    ]);
    let mut tx = Sender::<[u8; 2], _>::io(&mut writer, 2);
    for expected in [BrokenPipe, WriteZero] {
        let err = tx.alloc().unwrap().new_in_place([1u8, 2]).unwrap().send().unwrap_err();
        assert_eq!(err.kind(), expected);
    }
    tx.alloc().unwrap().new_in_place([3u8, 4]).unwrap().send().unwrap();
    assert_eq!(writer.output, [3, 4]);
}

#[test]
fn partial_or_unflushed_writes_poison_stream() {
    use std::io::ErrorKind::*;
    use Step::*;
    for written in [1, 2] {
        let writer = Writer::new([Write(written), Error(ConnectionReset)]);
        let mut tx = Sender::<[u8; 2], _>::io(writer, 2);
        let err = tx.alloc().unwrap().new_in_place([1u8, 2]).unwrap().send().unwrap_err();
        assert_eq!(err.kind(), ConnectionReset);
        assert_eq!(tx.alloc().err().unwrap().kind(), BrokenPipe);
    }
}
