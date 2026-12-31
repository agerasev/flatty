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

Flat message buffers with direct mapping to Rust types without packing/unpacking.

## Overview

Type called flat when it occupies a single contiguous memory area. Such types is useful when you need to store or send such object as a binary data while having convenient way to access its contents without serializing/deserializing.

This crate provides basic flat types and the way to create new user-defined composite flat types (using `#[flat]` attribute macro), which can be used almost like regular Rust `struct`s or `enum`s.

Also the crate can be used without `std` and even `alloc`.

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

`AsBytes` provides `as_bytes()`, `from_mut_bytes()` and `new_in_place_bytes()`. Its unsafe `as_mut_bytes()` method requires the caller to preserve the value's validity. For dynamically sized types the byte view includes spare capacity. Use `&value.as_bytes()[..value.size()]` to send just the occupied part.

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

### [DST](https://doc.rust-lang.org/reference/dynamically-sized-types.html)

Flat type can be dynamically sized (like `FlatVec`), in that case it exploits Rust's ability to operate `?Sized` types. User-defined flat struct can also be unsized (only last field is allowed to be unsized). Even flat enum can be unsized, but Rust doesn't natively support them yet so its contents could be accessed only via `as_ref`/`as_mut` methods returning a regular enum containing references to original enum contents.

### In-place initialization

Sized types can be instantiated as usual Rust type. But in case of DST Rust cannot construct it in usual manner on stack because its size isn't known at compile time. Instead we may initialize such types onto given memory area.

To do this we can use so-called emplacer - something that can initialize object onto given memory. For sized types its instance is also emplacer.

Use `new_in_place` or `default_in_place` with `&mut [MaybeUninit<u8>]`. With the `alloc` feature, `AlignedBytes::new(size, align)` provides such storage. Use `AlignedBytes::zeroed` or `AlignedBytes::from_slice` when you need an initialized buffer instead.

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

### Validation

`validate(&[u8])` and `from_bytes(&[u8])` are safe for all flat types. They check alignment, size and validity, including enum tags, booleans and container lengths. The latter returns a shared reference. Mutable borrowing of initialized input requires `AsBytes`. Assigning a padded struct through a mutable reference can deinitialize bytes even in a zero-filled buffer.

The same validator accepts `&[MaybeUninit<u8>]` through unsafe `validate_uninit`. The caller must know that the fields selected by the representation are initialized, including the tag and lengths themselves. Padding may remain uninitialized unless the type requires otherwise. For `AsBytes` the entire backing range must be initialized. This also applies to `from_uninit_bytes` and `from_mut_uninit_bytes`. The `_unchecked` casts additionally require correct layout and valid contents.

### Portability

Native numbers such as `u32` implement `AsBytes`. Their byte order and alignment depend on the target. For wire formats, use `u8` or the types in `flatty::wire`, such as `wire::Bool`, `wire::le::U32` and `wire::be::F64`. The traits live in `flatty-base` and are re-exported by `flatty`. The `flatty-wire` crate provides the concrete wire types.

When migrating, change `#[flat(portable = true)]` to `#[flat(wire = true)]` to keep all three guarantees. The `portable` flag now requests only a platform-independent representation. A portable enum can have unused payload bytes. For `AsBytes`, the macro checks that every variant of a sized enum fills the entire representation and rejects generic payload enums where it cannot prove this. Use `#[flat(sized = false, wire = true)]` for variable payload sizes.

Use a `#[flat]` tuple struct for ordered fields. Native Rust tuples do not guarantee field order.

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
