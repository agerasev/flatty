pub mod layout;
pub mod mem;

/// `const` version of [`usize::min`].
pub const fn min(a: usize, b: usize) -> usize {
    if a <= b {
        a
    } else {
        b
    }
}

/// Biggest number that is both lower or equal to `x` and a multiple of `m`.
pub const fn floor_mul(x: usize, m: usize) -> usize {
    (x / m) * m
}
