#![cfg(test)]

mod c_like_enum;
mod defaults;
mod generics;
mod not_default;
mod padding;
mod properties;
mod sized_enum;
mod sized_struct;
mod unsized_enum;
mod unsized_sized_enum;
mod unsized_struct;
mod wire;

// Only for checking the exact byte ranges occupied by initialized fields in
// the layout tests. Never call this on an entire padded value.
unsafe fn initialized(bytes: &[core::mem::MaybeUninit<u8>]) -> &[u8] {
    unsafe { core::slice::from_raw_parts(bytes.as_ptr().cast(), bytes.len()) }
}
