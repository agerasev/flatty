#![allow(dead_code)]

use flatty::{
    emplacer::from_fn,
    error::ErrorKind,
    flat,
    wire::{le, Bool},
    Emplacer, FlatVec,
};

#[flat(wire = true, default = true)]
struct WireStruct {
    a: u8,
    b: le::U16,
    c: le::U32,
    d: [le::U64; 4],
}

#[flat(wire = true)]
enum WireEnum {
    B(le::F32, WireStruct),
    C(WireStruct, le::F32),
}

#[flat(sized = false, wire = true, default = true)]
struct WireUnsizedStruct {
    a: le::U16,
    b: FlatVec<le::U32, le::U16>,
}

#[flat(sized = false, wire = true, default = true)]
enum WireUnsizedEnum {
    #[default]
    A,
    B(le::F32, WireStruct),
    C(WireUnsizedStruct),
}

#[test]
fn sized_variants_fill_their_representation() {
    use flatty::prelude::*;

    let value = WireEnum::B(le::F32::from(1.0), WireStruct::default());
    let mut bytes = value.as_bytes().to_vec();
    assert_eq!(bytes[0], 0);
    *WireEnum::from_mut_bytes(&mut bytes).unwrap() = WireEnum::C(WireStruct::default(), le::F32::from(0.0));
    assert_eq!(bytes[0], 1);
    assert!(bytes[1..].iter().all(|&b| b == 0));
}

#[test]
fn unsized_variant_initializes_unused_storage() {
    use core::mem::MaybeUninit;
    use flatty::prelude::*;

    let mut bytes = [MaybeUninit::uninit(); 64];
    let msg = WireUnsizedEnum::default_in_place(&mut bytes).unwrap();
    assert_eq!(msg.size(), 1);
    assert_eq!(msg.as_bytes(), &[0; 64]);
    let msg =
        WireUnsizedEnum::new_in_place(&mut bytes, WireUnsizedEnumInitB(le::F32::from(0.0), WireStruct::default())).unwrap();
    assert_eq!(msg.as_bytes()[0], 1);
    assert!(msg.as_bytes()[1..].iter().all(|&b| b == 0));
    WireUnsizedEnum::validate(msg.as_bytes()).unwrap();
}

#[test]
fn emplace_into_initialized_bytes() {
    let mut bytes = [0xff; 4];
    let vec: &mut FlatVec<u8, u8> = flatty::flat_vec![10, 20].emplace_bytes(&mut bytes).unwrap();
    vec.push(30).unwrap();
    assert_eq!(bytes, [3, 10, 20, 30]);

    let msg = WireUnsizedEnumInitA.emplace_bytes(&mut bytes).unwrap();
    assert!(matches!(msg.as_ref(), WireUnsizedEnumRef::A));
    assert_eq!(bytes, [0; 4]);
}

#[test]
fn safe_writer_initializes_and_validates_unsized_storage() {
    use core::mem::MaybeUninit;
    use flatty::AsBytes;

    let mut storage = [MaybeUninit::uninit(); 5];
    let init = from_fn::<FlatVec<Bool, u8>>(|bytes| {
        assert_eq!(bytes, [0; 5]);
        bytes[..3].copy_from_slice(&[2, 1, 0]);
        Ok(())
    });
    let vec = init.emplace(&mut storage).unwrap();
    assert_eq!(vec.as_slice(), [Bool::True, Bool::False]);
    assert_eq!(vec.as_bytes(), [2, 1, 0, 0, 0]);
}

#[test]
fn safe_writer_rejects_bad_layout_and_invalid_contents() {
    let mut bytes = [9, 8];
    let too_short = from_fn::<[u8; 3]>(|_| panic!("writer must not run"));
    assert_eq!(
        too_short.emplace_bytes(&mut bytes).unwrap_err().kind,
        ErrorKind::InsufficientSize
    );
    assert_eq!(bytes, [9, 8]);

    let invalid = from_fn::<Bool>(|dst| {
        assert_eq!(dst, [0]);
        dst[0] = 2;
        Ok(())
    });
    assert_eq!(invalid.emplace_bytes(&mut bytes).unwrap_err().kind, ErrorKind::InvalidData);
    assert_eq!(bytes, [2, 8]);
}

#[test]
fn safe_writer_keeps_bytes_initialized_on_error_or_panic() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut bytes = [9; 3];
    let fail = from_fn::<[u8; 2]>(|dst| {
        dst[0] = 42;
        Err(flatty::Error {
            kind: ErrorKind::Other,
            pos: 1,
        })
    });
    let error = fail.emplace_bytes(&mut bytes).unwrap_err();
    assert_eq!((error.kind, error.pos), (ErrorKind::Other, 1));
    assert_eq!(bytes, [42, 0, 9]);

    let result = catch_unwind(AssertUnwindSafe(|| {
        let init = from_fn::<[u8; 3]>(|dst| {
            dst[1] = 7;
            panic!("interrupted write")
        });
        init.emplace_bytes(&mut bytes).unwrap();
    }));
    assert!(result.is_err());
    assert_eq!(bytes, [0, 7, 0]);
}
