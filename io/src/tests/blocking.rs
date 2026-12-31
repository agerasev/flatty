use super::common::*;
use crate::{Receiver, RecvError, Sender};
use flatty::{portable::le::I32, vec::FromIterator};
use ringbuf_blocking::{traits::*, BlockingHeapRb};
use std::thread::spawn;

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
                .new_in_place(TestMsgInitB(I32::from(123456)))
                .unwrap()
                .send()
                .unwrap();

            sender
                .alloc()
                .unwrap()
                .new_in_place(TestMsgInitC(FromIterator((0..7).map(I32::from))))
                .unwrap()
                .send()
                .unwrap();
        }),
        spawn(move || {
            let mut receiver = Receiver::<TestMsg, _>::io(cons, MAX_SIZE);

            match receiver.recv().unwrap().as_ref() {
                TestMsgRef::A => (),
                _ => panic!(),
            }

            match receiver.recv().unwrap().as_ref() {
                TestMsgRef::B(x) => assert_eq!(i32::from(*x), 123456),
                _ => panic!(),
            }

            match receiver.recv().unwrap().as_ref() {
                TestMsgRef::C(v) => {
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
