use super::common::*;
use crate::{AsyncReceiver, AsyncSender, RecvError};
use async_ringbuf::{traits::*, AsyncHeapRb};
use flatty::{vec::FromIterator, wire::le::I32, FlatEnum};
use futures::{executor::block_on, join};

#[test]
fn unique() {
    block_on(async {
        let (prod, cons) = AsyncHeapRb::<u8>::new(17).split();
        join!(
            async move {
                let mut sender = AsyncSender::<TestMsg, _>::io(prod, MAX_SIZE);

                sender
                    .alloc()
                    .await
                    .unwrap()
                    .default_in_place()
                    .unwrap()
                    .send()
                    .await
                    .unwrap();

                sender
                    .alloc()
                    .await
                    .unwrap()
                    .new_in_place(test_msg::init::B(I32::from(123456)))
                    .unwrap()
                    .send()
                    .await
                    .unwrap();

                sender
                    .alloc()
                    .await
                    .unwrap()
                    .new_in_place(test_msg::init::C(FromIterator((0..7).map(I32::from))))
                    .unwrap()
                    .send()
                    .await
                    .unwrap();
            },
            async move {
                let mut receiver = AsyncReceiver::<TestMsg, _>::io(cons, MAX_SIZE);

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.view() {
                        test_msg::Ref::A => (),
                        _ => panic!(),
                    }
                }

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.view() {
                        test_msg::Ref::B(x) => assert_eq!(i32::from(*x), 123456),
                        _ => panic!(),
                    }
                }

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.view() {
                        test_msg::Ref::C(v) => {
                            assert!(v.iter().copied().map(i32::from).eq(0..7));
                        }
                        _ => panic!(),
                    }
                }

                match receiver.recv().await.err().unwrap() {
                    RecvError::Closed => (),
                    _ => panic!(),
                }
            }
        );
    });
}

#[test]
fn receives_exact_frames_and_enforces_limits() {
    use flatty::{AsBytes, FlatVec};
    type Message = FlatVec<u8, u8>;
    block_on(async {
        let mut rx = AsyncReceiver::<Message, _>::io(&[1, 42, 1, 43][..], 4);
        assert_eq!(rx.recv().await.unwrap().as_bytes(), [1, 42]);
        assert_eq!(rx.recv().await.unwrap().as_bytes(), [1, 43]);
        assert!(matches!(rx.recv().await, Err(RecvError::Closed)));
        let mut rx = AsyncReceiver::<Message, _>::io(&[2, 1, 2][..], 2);
        assert!(matches!(rx.recv().await, Err(RecvError::FrameTooLarge { limit: 2 })));
        let mut rx = AsyncReceiver::<(), _>::io(&[][..], 1);
        assert!(matches!(rx.recv().await, Err(RecvError::EmptyFrame)));
    });
}

#[test]
fn initial_errors_and_interrupted_writes() {
    use std::io::ErrorKind::*;
    use Step::*;
    let mut writer = Writer::new([Error(BrokenPipe), Write(0), Write(1), Error(Interrupted), Write(1), Flush]);
    block_on(async {
        let mut tx = AsyncSender::<[u8; 2], _>::io(&mut writer, 2);
        for expected in [BrokenPipe, WriteZero] {
            let frame = tx.alloc().await.unwrap().new_in_place([1u8, 2]).unwrap();
            assert_eq!(frame.send().await.unwrap_err().kind(), expected);
        }
        let frame = tx.alloc().await.unwrap().new_in_place([3u8, 4]).unwrap();
        frame.send().await.unwrap();
    });
    assert_eq!(writer.output, [3, 4]);
}

#[test]
fn pending_write_and_flush_resume_without_duplication() {
    use core::{
        future::Future,
        pin::Pin,
        task::{Context, Waker},
    };
    use Step::*;
    let mut writer = Writer::new([Write(1), Pending, Write(1), Pending, Flush]);
    let mut tx = AsyncSender::<[u8; 2], _>::io(&mut writer, 2);
    let mut send = block_on(tx.alloc()).unwrap().new_in_place([1u8, 2]).unwrap().send();
    let mut cx = Context::from_waker(Waker::noop());
    assert!(Pin::new(&mut send).poll(&mut cx).is_pending());
    assert!(Pin::new(&mut send).poll(&mut cx).is_pending());
    block_on(send).unwrap();
    assert_eq!(writer.output, [1, 2]);
}

#[test]
fn cancellation_after_progress_rejects_another_message() {
    use core::{
        future::Future,
        pin::Pin,
        task::{Context, Waker},
    };
    use std::io::ErrorKind;
    use Step::*;
    for steps in [std::vec![Pending], std::vec![Write(1), Pending], std::vec![Write(2), Pending]] {
        let mut writer = Writer::new(steps);
        let mut tx = AsyncSender::<[u8; 2], _>::io(&mut writer, 2);
        {
            let mut send = block_on(tx.alloc()).unwrap().new_in_place([1u8, 2]).unwrap().send();
            assert!(Pin::new(&mut send).poll(&mut Context::from_waker(Waker::noop())).is_pending());
        }
        let err = block_on(tx.alloc()).err().map(|e| e.kind());
        assert_eq!(err, (!writer.output.is_empty()).then_some(ErrorKind::BrokenPipe));
    }
}
