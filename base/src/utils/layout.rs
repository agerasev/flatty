use crate::{
    error::{Error, ErrorKind},
    traits::FlatLayout,
};
use core::{alloc::Layout, array, mem};

/// The least storage needed by a possibly unsized final field.
pub const fn tail<T: FlatLayout + ?Sized>() -> Layout {
    match Layout::from_size_align(T::MIN_SIZE, T::ALIGN) {
        Ok(layout) => layout,
        Err(_) => panic!("invalid flat field layout"),
    }
}

/// A struct's fields or a single enum variant's payload, in declaration order.
///
/// Offsets are relative to the start of the fields. The enclosing type adds
/// the tag, if present, and rounds the total size up to its own alignment.
pub struct Fields<const N: usize> {
    pub offsets: [usize; N],
    pub min_size: usize,
}

impl<const N: usize> Fields<N> {
    /// Apply the C layout rules to a sized prefix and the final field.
    pub const fn new(fields: [Layout; N]) -> Self {
        let mut offsets = [0; N];
        let mut layout = Layout::new::<()>();
        let mut i = 0;
        while i < N {
            let Ok((next, pos)) = layout.extend(fields[i]) else {
                panic!("flat fields exceed the maximum layout size");
            };
            offsets[i] = pos;
            layout = next;
            i += 1;
        }
        Self {
            offsets,
            min_size: layout.size(),
        }
    }

    /// The smallest variant may fit even if the selected variant does not.
    pub fn check_len(&self, len: usize, pos: usize) -> Result<(), Error> {
        if len < self.min_size {
            Err(Error {
                kind: ErrorKind::InsufficientSize,
                pos,
            })
        } else {
            Ok(())
        }
    }

    /// Include inter-field padding in the preceding field's slice, giving
    /// the final field all remaining space for its dynamically sized tail.
    pub fn split_mut<'a, T>(&self, mut bytes: &'a mut [T]) -> [&'a mut [T]; N] {
        let len = bytes.len();
        array::from_fn(|i| {
            let end = self.offsets.get(i + 1).copied().unwrap_or(len);
            let (field, rest) = mem::take(&mut bytes).split_at_mut(end - self.offsets[i]);
            bytes = rest;
            field
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn offsets_and_disjoint_fields_follow_c_layout() {
        #[repr(C)]
        struct Example(u8, u32, (), u8);

        const FIELDS: Fields<4> = Fields::new([
            Layout::new::<u8>(),
            Layout::new::<u32>(),
            Layout::new::<()>(),
            Layout::new::<u8>(),
        ]);
        assert_eq!(
            FIELDS.offsets,
            [
                offset_of!(Example, 0),
                offset_of!(Example, 1),
                offset_of!(Example, 2),
                offset_of!(Example, 3),
            ]
        );
        assert_eq!(FIELDS.min_size, offset_of!(Example, 3) + 1);
        let mut bytes = [0; 16];
        let [first, second, empty, tail] = FIELDS.split_mut(&mut bytes);
        assert!(empty.is_empty());
        first[0] = 1;
        second[0] = 2;
        tail[0] = 3;
        assert_eq!(bytes[offset_of!(Example, 0)], 1);
        assert_eq!(bytes[offset_of!(Example, 1)], 2);
        assert_eq!(bytes[offset_of!(Example, 3)], 3);
    }
}
