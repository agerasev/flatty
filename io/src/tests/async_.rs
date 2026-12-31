use super::common::*;
use crate::{AsyncReceiver, AsyncSender, RecvError};
use async_ringbuf::{traits::*, AsyncHeapRb};
use flatty::{portable::le::I32, vec::FromIterator};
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
                    .new_in_place(TestMsgInitB(I32::from(123456)))
                    .unwrap()
                    .send()
                    .await
                    .unwrap();

                sender
                    .alloc()
                    .await
                    .unwrap()
                    .new_in_place(TestMsgInitC(FromIterator((0..7).map(I32::from))))
                    .unwrap()
                    .send()
                    .await
                    .unwrap();
            },
            async move {
                let mut receiver = AsyncReceiver::<TestMsg, _>::io(cons, MAX_SIZE);

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.as_ref() {
                        TestMsgRef::A => (),
                        _ => panic!(),
                    }
                }

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.as_ref() {
                        TestMsgRef::B(x) => assert_eq!(i32::from(*x), 123456),
                        _ => panic!(),
                    }
                }

                {
                    let guard = receiver.recv().await.unwrap();
                    match guard.as_ref() {
                        TestMsgRef::C(v) => {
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
