# flatty

[![Crates.io][crates_badge]][crates]
[![Docs.rs][docs_badge]][docs]
[![Gitlab CI][gitlab_badge]][gitlab]
[![License][license_badge]][license]

[crates_badge]: https://img.shields.io/crates/v/flatty.svg
[docs_badge]: https://docs.rs/flatty/badge.svg
[gitlab_badge]: https://gitlab.com/agerasev/flatty/badges/master/pipeline.svg
[license_badge]: https://img.shields.io/crates/l/flatty.svg

[crates]: https://crates.io/crates/flatty
[docs]: https://docs.rs/flatty
[gitlab]: https://gitlab.com/agerasev/flatty/-/pipelines?scope=branches&ref=master
[license]: #license

Flatty lets you access message buffers directly as Rust values.

## Overview

A flat value occupies a single contiguous region of memory. Once you validate its representation, you can borrow fields directly from the buffer. This avoids allocating and decoding a separate object.

Use `#[flat]` on a struct or enum to generate its layout, validation and in-place initialization code. Built-in containers include `FlatVec`, `FlatString` and `FlexVec`.

The workspace requires Rust 1.101 or later. Disable default features for `no_std` without allocation. Enable `alloc` for owned aligned storage.

## Concepts

### Conversion

A `Flat` value can contain uninitialized padding, including bytes left unused by an enum variant. Its `as_uninit_bytes()` method returns `&[MaybeUninit<u8>]`, which lets you copy the representation without reading those bytes.

Flat types can provide three independent guarantees.

| Trait | Guarantee | Macro option |
| --- | --- | --- |
| `AsBytes` | Every byte stays initialized, including spare capacity. | `as_bytes = true` |
| `Unaligned` | The value can start at any byte address. | `unaligned = true` |
| `Portable` | Layout and interpretation agree across platforms. | `portable = true` |

A type with all three automatically implements `Wire`. Use `#[flat(wire = true)]` to request all three guarantees together.

`AsBytes` provides `as_bytes()`, `from_mut_bytes()` and `new_in_place_bytes()`. Its unsafe `as_mut_bytes()` method requires the caller to preserve the value's validity. For dynamically sized types the byte view includes spare capacity. For a `Wire` message, `value.used_bytes()` returns just the occupied part.

```rust
use flatty::{flat, prelude::*, wire::le};

#[flat(wire = true)]
struct Header {
    kind: u8,
    len: le::U16,
}

let mut buf = [1, 7, 0];
let header = Header::from_mut_bytes(&mut buf).unwrap();
header.len = le::U16::from(42);
assert_eq!(header.as_bytes(), &[1, 42, 0]);
```

### Dynamically sized types

The last field of a `#[flat(sized = false)]` struct can be [dynamically sized](https://doc.rust-lang.org/reference/dynamically-sized-types.html), such as a `FlatVec`. For an unsized enum, the macro generates a struct that implements `FlatEnum`. Its `view()` and `view_mut()` methods borrow the active variant's fields.

Use `FlatVec<T, L>` for fixed-size elements and `FlexVec<T, L>` for variable-size elements. The length or offset type `L` determines which lengths fit in the header. For repeated appends, keep a `FlexVec::appender()` so each push can start at the previous item.

The length of a vector and its backing capacity serve different purposes. For example, a `FlatVec<u8, u8>` holding three elements in a 16-byte allocation has four occupied bytes, including the length. Its `used_bytes()` returns those four bytes. Its `as_bytes()` exposes all 16, so every spare slot must be initialized. A slot can also be swapped between vectors with different length types. Flatty initializes spare slots when constructing the vector. Removing an element does not erase its bytes.

### In-place initialization

An emplacer initializes a value directly in the supplied storage. A sized flat value is its own emplacer. An emplacer for a dynamically sized type uses the buffer length to determine how much storage is available.

Every `#[flat]` struct and enum gets a snake_case module with the same visibility as the type. For example, `Report` gets `report::Init`. If that module name is taken, use `#[flat(module = "my_report")]`.

Each field accepts an emplacer, so you can mix ordinary values and nested initializers. For enums, `status::init::Ready` lets you omit the types of the other variants' fields. Use `FlatLayout::from_init` to build an owned value of any sized flat type.

```rust
use flatty::{flat, FlatEnum, FlatLayout};

#[flat]
enum Status { Idle, Ready(u32) }

#[flat]
struct Report { id: u8, status: Status }

let report = Report::from_init(report::Init {
    id: 1u8,
    status: status::init::Ready(42u32),
}).unwrap();
assert_eq!(report.status.tag(), status::Tag::Ready);
assert!(matches!(report.status.view(), status::Ref::Ready(42)));
```

For any `E: FlatEnum`, `tag()`, `view()` and `view_mut()` return `E::Tag`, `E::Ref<'_>` and `E::Mut<'_>`. Payload views contain field references. For a fieldless enum the methods borrow the enum directly.

For a sized type, `#[flat(default = true)]` generates `Default`. For an unsized type it generates `FlatDefault` with a named `report::DefaultInit`. On an enum mark the selected variant with `#[default]`. Only that variant needs defaultable fields.

Use `new_in_place` or `default_in_place` with `&mut [MaybeUninit<u8>]`. With the `alloc` feature, `Aligned::new(size, align)` provides such storage. Use `Aligned::zeroed` or `Aligned::from_slice` when you need an initialized buffer instead.

For an `AsBytes` target, call `emplacer.emplace_bytes(&mut buf)` directly on initialized bytes. To write a custom initializer in safe Rust, use `emplacer::from_fn`. It checks alignment and size, zeroes the target's storage, calls your writer and validates the result. If the writer fails, the buffer remains initialized but its contents may have changed.

```rust
use flatty::{emplacer::from_fn, wire::Bool, Emplacer};

let mut buf = [0u8; 1];
let init = from_fn::<Bool>(|bytes| {
    bytes[0] = 1;
    Ok(())
});
assert_eq!(*init.emplace_bytes(&mut buf).unwrap(), Bool::True);
```

For fallible replacement, end the existing borrow and call `new_in_place` again on the original storage. Calling `assign_in_place` on a live value is unsafe because a failing emplacer may leave a partially written value. The caller must guarantee validity even on error or panic.

An emplacer can report an estimated backing size in bytes through `size_hint()`. Generated initializers include the header, active payload and final alignment. An unknown tail size or arithmetic overflow returns `None`. For bulk construction, `FlexVec::appender().extend(iter)` uses hints when more items follow, then gives the last item all remaining storage. An underestimated custom hint can cause a short-buffer error. All earlier entries remain valid.

Retry with more space only on `ErrorKind::InsufficientSize`. A `LengthOverflow` means the length or offset cannot be represented, even with more storage. A retry needs a fresh initializer because emplacement consumes it.

### Validation

`validate(&[u8])` and `from_bytes(&[u8])` are safe for all flat types. They check alignment, size and validity, including enum tags, booleans and container lengths. The latter returns a shared reference. Mutable borrowing of initialized input requires `AsBytes`. Assigning a padded struct through a mutable reference can deinitialize bytes even in a zero-filled buffer.

The same validator accepts `&[MaybeUninit<u8>]` through unsafe `validate_uninit`. The caller must know that the fields selected by the representation are initialized, including the tag and lengths themselves. Padding may remain uninitialized unless the type requires otherwise. For `AsBytes` the entire backing range must be initialized. This also applies to `from_uninit_bytes` and `from_mut_uninit_bytes`. The `_unchecked` casts additionally require correct layout and valid contents.

For a protocol that carries one message per frame, `Wire::from_bytes_exact` rejects trailing bytes. To read consecutive self-delimiting values, `Wire::split_prefix` returns the first value with its storage limited to its occupied bytes and a slice of the remaining input. It rejects zero-length values so a loop always advances.

### Portability

Native numbers such as `u32` implement `AsBytes`. Their byte order and alignment depend on the target. For wire formats, use `u8` or the types in `flatty::wire`, such as `wire::Bool`, `wire::le::U32` and `wire::be::F64`. The traits live in `flatty-base` and are re-exported by `flatty`. The `flatty-wire` crate provides the concrete wire types.

### Wire enums

A sized `#[flat(wire = true)]` enum keeps native constructors and patterns when it has no fields, has one variant, or every variant declares the same field types with the same counts. Field names and order can differ.

Otherwise the macro generates private storage with a one-byte tag and enough space for the largest variant. Rust determines that size separately for each set of type arguments. Construction zeroes unused bytes. Validation accepts arbitrary initialized values in those bytes and checks the active fields. Moving or copying a message preserves its entire representation.

```rust
use flatty::{flat, prelude::*};

#[flat(wire = true)]
enum Command<T> {
    Stop,
    Set(T),
}

type Frame = Command<[u8; 4]>;
let mut frame = Frame::from_init(command::init::Set([1u8, 2, 3, 4])).unwrap();
if let command::Mut::Set(value) = frame.view_mut() {
    value[0] = 7;
}
assert_eq!(frame.as_bytes(), [1, 7, 2, 3, 4]);
frame = Frame::from_init(command::init::Stop).unwrap();
assert_eq!(frame.as_bytes(), [0; 5]);
```

The macro compares field types as written. For a concrete enum with different types of equal size, `#[flat(as_bytes = true, unaligned = true, portable = true)]` asks the compiler to check that every variant fills the native layout without padding. Use `sized = false` when the occupied size should end at the active payload.

Use a `#[flat]` tuple struct for ordered fields. Native Rust tuples do not guarantee field order.

### Separate wire representations

Add `flatty-repr` alongside `flatty` to derive a wire companion for an ordinary Rust struct or enum. One import brings both the `WireRepr` trait and the derive macro into scope. The native value keeps its constructors and pattern matching. Only the companion needs a flat layout.

```rust
use flatty::Wire;
use flatty_repr::WireRepr;

#[derive(WireRepr)]
enum Command { Stop, Set(u16) }

let frame = WireCommand::from(Command::Set(0x1234));
assert_eq!(frame.used_bytes(), [1, 0x34, 0x12]);
assert!(matches!(Command::from(frame), Command::Set(0x1234)));
```

By default, the companion is named `WireCommand`. Override the name with `#[wire(name = "Packet")]`. Every field uses its `WireRepr::Repr`, including aliases, generic arguments and nested messages. The representation must implement `Copy`. Fixed-width native numbers use little endian, `bool` uses `wire::Bool`, and explicit wire numbers keep their byte order. Arrays convert element by element.

In generic code, call `value.into_wire()` and `T::from_wire(repr)`. The derive also implements `From` in both directions for each generated companion.

A generated companion represents itself. For your own sized `Wire` type, use `#[derive(WireRepr)]` with `#[wire(identity)]` to keep its existing representation without generating another type. See [flatty-repr](repr/src/lib.rs) for examples.

### Owned storage and shared memory

With `alloc`, `FlatOwned<F>` is a `FlatWrap<F, Aligned>`. Use `FlatOwned::with_capacity(bytes, init)` to initialize a value in a fresh allocation. The requested size includes headers and alignment. To supply your own storage and recover it on failure, use `FlatWrap::try_new_in_place` or `try_new_in_place_bytes`. These return the error and the owner together. The contents may have changed.

When both peers agree on a native layout, store a `Flat` value in `[MaybeUninit<u8>]`. The handoff must establish that the writer initialized the active fields and has stopped writing. The unsafe `FlatWrap::try_from_wrapped_uninit_bytes` checks the layout and contents under that assumption and returns the storage guard on failure. With `alloc`, `FlatWrap::copy_from(value)` safely takes an independent copy of the occupied storage, including any padding.

### Streams

`flatty-io` sends and receives self-delimiting frames without an extra length header. Senders require `Wire`. Receivers can also read a native `Flat` representation when the stream includes its alignment padding. Each frame must have a positive size that can be determined from its contents.

The stream adapters enforce `max_msg_len` and distinguish a clean end of stream from a truncated message. If a send fails or is cancelled after writing any bytes, start a new stream. Reusing the interrupted sender returns `BrokenPipe`.

## Migration notes

| Previous API | Current API |
| --- | --- |
| Automatic `WireRepr` for every `Wire` | Add `#[derive(flatty_repr::WireRepr)]` and `#[wire(identity)]` to custom wire types used as messages or fields. |
| Generic `T::Repr::from(value)` and `repr.into()` | Use `value.into_wire()` and `T::from_wire(repr)` for `T: WireRepr`. |
| `#[flat(wire_repr = "WireCommand")]` | Use `#[derive(flatty_repr::WireRepr)]` on `Command`. Add `#[flat]` separately if the native type also needs a flat layout. |
| `Message::new(init)` | Import `FlatLayout` and call `Message::from_init(init)`. |
| `MessageInit`, `MessageInitSet`, `message_init::Set` | Use `message::Init` or the variant initializer `message::init::Set`. |
| `MessageTag`, `MessageRef`, `MessageMut` | Match on `message::Tag`, `message::Ref`, `message::Mut`. For explicit view types use `<Message as FlatEnum>::Ref<'_>` or `<Message as FlatEnum>::Mut<'_>`. |
| Enum `tag()`, `as_ref()`, `as_mut()` | Import `FlatEnum` and call `tag()`, `view()`, `view_mut()`. |
| `flatty-portable`, `flatty::portable` | `flatty-wire`, `flatty::wire` |
| `#[flat(portable = true)]` | Use `#[flat(wire = true)]` for all three guarantees. The `portable` option now requests platform independence alone. |
| `FlatBase`, `FlatUnsized` | `FlatLayout` covers both sized and dynamically sized representations. Sized `Flat` types get the implementation automatically. |
| `T: FlatSized`, `T::SIZE` | Use `T: Flat + Sized` and `size_of::<T>()`. |
| `AlignedBytes` | `Aligned` defaults to potentially uninitialized storage. `Aligned<u8>` holds initialized bytes. |
| Wire number `from_bytes(array)` and `to_bytes()` | Use `from_array` and `to_array` for owned arrays. `from_bytes(&slice)` validates and borrows. |
| Bitwise wire float equality | Comparisons follow native floats, including NaN and signed zero. Compare or hash `to_array()` for exact bits. |
| Custom numeric length types | Implement the checked `stavec 0.5` length contract re-exported as `flatty::vec::Length`. Native unsigned integers and fixed-endian `U16`, `U32` and `U64` already implement it. |

## Examples

You can find some examples on how to create and use flat types in [`tests`](tests/src/) directory.

## License

Licensed under either of

 * Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any
additional terms or conditions.
