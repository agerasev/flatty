use crate::{impl_traits_for_native, AsBytes, Portable, Unaligned};
use core::mem::MaybeUninit;
use core::{
    cmp::{Ord, Ordering, PartialOrd},
    ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Rem, RemAssign, Sub, SubAssign},
};
use flatty_base::{
    error::Error,
    traits::{Flat, FlatValidate},
};
use num_traits::{Bounded, FromPrimitive, Num, NumCast, One, Signed, ToPrimitive, Unsigned, Zero};

/// Generic portable integer. Has alignment == 1.
///
/// Parameters:
/// + `BE`: Endianness. `false` => little-endian, `true` => big-endian.
/// + `N`: Width in bytes.
/// + `S`: Whether this type is signed (`true`) or unsigned (`false`).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Int<const BE: bool, const N: usize, const S: bool> {
    bytes: [u8; N],
}

impl<const BE: bool, const N: usize, const S: bool> Default for Int<BE, N, S> {
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const BE: bool, const N: usize, const S: bool> Int<BE, N, S> {
    pub const fn from_array(bytes: [u8; N]) -> Self {
        Self { bytes }
    }
    pub const fn to_array(self) -> [u8; N] {
        self.bytes
    }

    const MSB: usize = const {
        if BE {
            0
        } else {
            N - 1
        }
    };
    const LSB: usize = const {
        if BE {
            N - 1
        } else {
            0
        }
    };

    pub const ZERO: Self = Self { bytes: [0; N] };
    pub const ONE: Self = const {
        let mut this = Self::ZERO;
        this.bytes[Self::LSB] = 1;
        this
    };

    pub const MIN: Self = const {
        let mut this = Self::ZERO;
        if S {
            this.bytes[Self::MSB] = 0x80;
        }
        this
    };
    pub const MAX: Self = const {
        let mut this = Self { bytes: [0xff; N] };
        if S {
            this.bytes[Self::MSB] = 0x7f;
        }
        this
    };

    const fn sign_bit(&self) -> bool {
        if S {
            (self.bytes[Self::MSB] & 0x80) != 0
        } else {
            false
        }
    }

    /// Extend to wider integer type.
    /// For signed integers sign is extended.
    pub fn extend<const M: usize>(self) -> Int<BE, M, S> {
        const {
            assert!(M >= N);
        }
        let mut new = Int::<BE, M, S>::default();
        let ext = if S && self.sign_bit() { 0xff } else { 0x00 };
        if BE {
            new.bytes[(M - N)..].copy_from_slice(&self.bytes);
            new.bytes[..(M - N)].fill(ext);
        } else {
            new.bytes[..N].copy_from_slice(&self.bytes);
            new.bytes[N..].fill(ext);
        }
        new
    }
    /// Trucate to narrower integer type.
    /// All extra bits including sign are ignored.
    pub fn truncate_unchecked<const M: usize>(self) -> Int<BE, M, S> {
        const {
            assert!(M <= N);
        }
        let mut new = Int::<BE, M, S>::default();
        if BE {
            new.bytes.copy_from_slice(&self.bytes[(N - M)..]);
        } else {
            new.bytes.copy_from_slice(&self.bytes[..M]);
        }
        new
    }
}

impl<const BE: bool, const N: usize, const S: bool> Ord for Int<BE, N, S> {
    fn cmp(&self, other: &Self) -> Ordering {
        if S {
            match other.sign_bit().cmp(&self.sign_bit()) {
                Ordering::Equal => (),
                other => return other,
            }
        }
        if BE {
            for (a, b) in self.bytes.iter().zip(&other.bytes) {
                match a.cmp(b) {
                    Ordering::Equal => (),
                    other => return other,
                }
            }
        } else {
            for (a, b) in self.bytes.iter().zip(&other.bytes).rev() {
                match a.cmp(b) {
                    Ordering::Equal => (),
                    other => return other,
                }
            }
        }
        Ordering::Equal
    }
}
impl<const BE: bool, const N: usize, const S: bool> PartialOrd for Int<BE, N, S> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<const BE: bool, const N: usize, const S: bool> Int<BE, N, S> {
    pub fn truncate_saturating<const M: usize>(&self) -> Int<BE, M, S> {
        self.clamp(&Int::<BE, M, S>::MIN.extend::<N>(), &Int::<BE, M, S>::MAX.extend::<N>())
            .truncate_unchecked::<M>()
    }
}

impl<const N: usize, const S: bool> From<Int<true, N, S>> for Int<false, N, S> {
    fn from(value: Int<true, N, S>) -> Self {
        let mut bytes = value.bytes;
        bytes.reverse();
        Self { bytes }
    }
}
impl<const N: usize, const S: bool> From<Int<false, N, S>> for Int<true, N, S> {
    fn from(value: Int<false, N, S>) -> Self {
        let mut bytes = value.bytes;
        bytes.reverse();
        Self { bytes }
    }
}

unsafe impl<const BE: bool, const N: usize, const S: bool> FlatValidate for Int<BE, N, S> {
    unsafe fn validate_unchecked(_: &[MaybeUninit<u8>]) -> Result<(), Error> {
        Ok(())
    }
}

unsafe impl<const BE: bool, const N: usize, const S: bool> Flat for Int<BE, N, S> {}

unsafe impl<const BE: bool, const N: usize, const S: bool> AsBytes for Int<BE, N, S> {}
unsafe impl<const BE: bool, const N: usize, const S: bool> Unaligned for Int<BE, N, S> {}
unsafe impl<const BE: bool, const N: usize, const S: bool> Portable for Int<BE, N, S> {}

macro_rules! derive_int {
    ($self:ty, $native:ty, $from_bytes:ident, $to_bytes:ident$(,)?) => {
        impl $self {
            fn from_native(n: $native) -> Self {
                Int::from_array(n.$to_bytes())
            }
            fn to_native(self) -> $native {
                <$native>::$from_bytes(self.to_array())
            }
        }

        impl From<$native> for $self {
            fn from(n: $native) -> Self {
                Self::from_native(n)
            }
        }
        impl From<$self> for $native {
            fn from(s: $self) -> Self {
                s.to_native()
            }
        }

        impl NumCast for $self {
            fn from<T: ToPrimitive>(n: T) -> Option<Self> {
                Some(Self::from_native(<$native as NumCast>::from::<T>(n)?))
            }
        }
        impl ToPrimitive for $self {
            fn to_u64(&self) -> Option<u64> {
                self.to_native().to_u64()
            }
            fn to_i64(&self) -> Option<i64> {
                self.to_native().to_i64()
            }
            // The num-traits defaults would narrow to a 64-bit integer first.
            fn to_u128(&self) -> Option<u128> {
                self.to_native().to_u128()
            }
            fn to_i128(&self) -> Option<i128> {
                self.to_native().to_i128()
            }
            fn to_f32(&self) -> Option<f32> {
                self.to_native().to_f32()
            }
            fn to_f64(&self) -> Option<f64> {
                self.to_native().to_f64()
            }
        }
        impl FromPrimitive for $self {
            fn from_u64(n: u64) -> Option<Self> {
                Some(Self::from_native(<$native>::from_u64(n)?))
            }
            fn from_i64(n: i64) -> Option<Self> {
                Some(Self::from_native(<$native>::from_i64(n)?))
            }
            fn from_u128(n: u128) -> Option<Self> {
                <$native>::from_u128(n).map(Self::from_native)
            }
            fn from_i128(n: i128) -> Option<Self> {
                <$native>::from_i128(n).map(Self::from_native)
            }
            fn from_f64(n: f64) -> Option<Self> {
                <$native>::from_f64(n).map(Self::from_native)
            }
        }

        impl Num for $self {
            type FromStrRadixErr = <$native as Num>::FromStrRadixErr;
            fn from_str_radix(str: &str, radix: u32) -> Result<Self, Self::FromStrRadixErr> {
                Ok(Self::from_native(<$native as Num>::from_str_radix(str, radix)?))
            }
        }

        impl Bounded for $self {
            fn min_value() -> Self {
                Self::MIN
            }
            fn max_value() -> Self {
                Self::MAX
            }
        }

        impl One for $self {
            fn one() -> Self {
                Self::ONE
            }
        }
        impl Zero for $self {
            fn zero() -> Self {
                Self::ZERO
            }
            fn is_zero(&self) -> bool {
                *self == Self::ZERO
            }
        }

        impl Add for $self {
            type Output = Self;
            fn add(self, rhs: Self) -> Self {
                Self::from_native(self.to_native() + rhs.to_native())
            }
        }
        impl Sub for $self {
            type Output = Self;
            fn sub(self, rhs: Self) -> Self {
                Self::from_native(self.to_native() - rhs.to_native())
            }
        }
        impl Mul for $self {
            type Output = Self;
            fn mul(self, rhs: Self) -> Self {
                Self::from_native(self.to_native() * rhs.to_native())
            }
        }
        impl Div for $self {
            type Output = Self;
            fn div(self, rhs: Self) -> Self {
                Self::from_native(self.to_native() / rhs.to_native())
            }
        }
        impl Rem for $self {
            type Output = Self;
            fn rem(self, rhs: Self) -> Self {
                Self::from_native(self.to_native() % rhs.to_native())
            }
        }

        impl AddAssign for $self {
            fn add_assign(&mut self, rhs: Self) {
                *self = self.add(rhs);
            }
        }
        impl SubAssign for $self {
            fn sub_assign(&mut self, rhs: Self) {
                *self = self.sub(rhs);
            }
        }
        impl MulAssign for $self {
            fn mul_assign(&mut self, rhs: Self) {
                *self = self.mul(rhs);
            }
        }
        impl DivAssign for $self {
            fn div_assign(&mut self, rhs: Self) {
                *self = self.div(rhs);
            }
        }
        impl RemAssign for $self {
            fn rem_assign(&mut self, rhs: Self) {
                *self = self.rem(rhs);
            }
        }

        impl_traits_for_native!($self, $native);

        #[cfg(feature = "ufmt")]
        impl ufmt::uDebug for $self {
            fn fmt<W: ufmt::uWrite + ?Sized>(&self, f: &mut ufmt::Formatter<'_, W>) -> Result<(), W::Error> {
                <$native as ufmt::uDebug>::fmt(&self.to_native(), f)
            }
        }
        #[cfg(feature = "ufmt")]
        impl ufmt::uDisplay for $self {
            fn fmt<W: ufmt::uWrite + ?Sized>(&self, f: &mut ufmt::Formatter<'_, W>) -> Result<(), W::Error> {
                <$native as ufmt::uDisplay>::fmt(&self.to_native(), f)
            }
        }
    };
}

macro_rules! derive_int_signed {
    ($self:ty, $native:ty, $from_bytes:ident, $to_bytes:ident$(,)?) => {
        derive_int!($self, $native, $from_bytes, $to_bytes);

        impl Signed for $self {
            fn abs(&self) -> Self {
                Self::from_native(self.to_native().abs())
            }
            fn abs_sub(&self, other: &Self) -> Self {
                Self::from_native(self.to_native().abs_sub(&other.to_native()))
            }
            fn signum(&self) -> Self {
                Self::from_native(self.to_native().signum())
            }
            fn is_positive(&self) -> bool {
                self.to_native().is_positive()
            }
            fn is_negative(&self) -> bool {
                self.to_native().is_negative()
            }
        }

        impl Neg for $self {
            type Output = Self;
            fn neg(self) -> Self::Output {
                Self::from_native(-self.to_native())
            }
        }
    };
}

macro_rules! derive_int_unsigned {
    ($self:ty, $native:ty, $from_bytes:ident, $to_bytes:ident$(,)?) => {
        derive_int!($self, $native, $from_bytes, $to_bytes);

        impl Unsigned for $self {}

        // SAFETY: the wire format is a bijection of a native unsigned
        // integer. TryFrom checks both the host and the header widths.
        unsafe impl stavec::traits::Length for $self {
            const ZERO: Self = <$self>::ZERO;
            const MAX: Self = <$self>::MAX;

            fn from_usize(value: usize) -> Option<Self> {
                <$native>::try_from(value).ok().map(Self::from_native)
            }

            fn to_usize(self) -> Option<usize> {
                usize::try_from(self.to_native()).ok()
            }
        }
    };
}

macro_rules! derive_le_int_signed {
    ($self:ty, $native:ty $(,)?) => {
        derive_int_signed!($self, $native, from_le_bytes, to_le_bytes);
    };
}

macro_rules! derive_le_int_unsigned {
    ($self:ty, $native:ty $(,)?) => {
        derive_int_unsigned!($self, $native, from_le_bytes, to_le_bytes);
    };
}

macro_rules! derive_be_int_signed {
    ($self:ty, $native:ty $(,)?) => {
        derive_int_signed!($self, $native, from_be_bytes, to_be_bytes);
    };
}

macro_rules! derive_be_int_unsigned {
    ($self:ty, $native:ty $(,)?) => {
        derive_int_unsigned!($self, $native, from_be_bytes, to_be_bytes);
    };
}

derive_le_int_unsigned!(Int<false, 2, false>, u16);
derive_le_int_unsigned!(Int<false, 4, false>, u32);
derive_le_int_unsigned!(Int<false, 8, false>, u64);
derive_le_int_unsigned!(Int<false, 16, false>, u128);
derive_le_int_signed!(Int<false, 2, true>, i16);
derive_le_int_signed!(Int<false, 4, true>, i32);
derive_le_int_signed!(Int<false, 8, true>, i64);
derive_le_int_signed!(Int<false, 16, true>, i128);

derive_be_int_unsigned!(Int<true, 2, false>, u16);
derive_be_int_unsigned!(Int<true, 4, false>, u32);
derive_be_int_unsigned!(Int<true, 8, false>, u64);
derive_be_int_unsigned!(Int<true, 16, false>, u128);
derive_be_int_signed!(Int<true, 2, true>, i16);
derive_be_int_signed!(Int<true, 4, true>, i32);
derive_be_int_signed!(Int<true, 8, true>, i64);
derive_be_int_signed!(Int<true, 16, true>, i128);

pub mod le {
    pub type Int<const N: usize, const S: bool> = super::Int<false, N, S>;

    pub type U16 = Int<2, false>;
    pub type U24 = Int<3, false>;
    pub type U32 = Int<4, false>;
    pub type U64 = Int<8, false>;
    pub type U128 = Int<16, false>;
    pub type I16 = Int<2, true>;
    pub type I24 = Int<3, true>;
    pub type I32 = Int<4, true>;
    pub type I64 = Int<8, true>;
    pub type I128 = Int<16, true>;
}

pub mod be {
    pub type Int<const N: usize, const S: bool> = super::Int<true, N, S>;

    pub type U16 = Int<2, false>;
    pub type U24 = Int<3, false>;
    pub type U32 = Int<4, false>;
    pub type U64 = Int<8, false>;
    pub type U128 = Int<16, false>;
    pub type I16 = Int<2, true>;
    pub type I24 = Int<3, true>;
    pub type I32 = Int<4, true>;
    pub type I64 = Int<8, true>;
    pub type I128 = Int<16, true>;
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! for_each_type {
        (($( $type:ty ),+), $block:block) => {{
            $(
                {
                    type T = $type;
                    $block
                }
            )+
        }};
    }

    macro_rules! for_each_native {
        ($block:block) => {
            #[allow(dead_code)]
            {
                {
                    type P = le::U16;
                    type N = u16;
                    $block
                }
                {
                    type P = le::U32;
                    type N = u32;
                    $block
                }
                {
                    type P = le::U64;
                    type N = u64;
                    $block
                }
                {
                    type P = le::U128;
                    type N = u128;
                    $block
                }
                {
                    type P = le::I16;
                    type N = i16;
                    $block
                }
                {
                    type P = le::I32;
                    type N = i32;
                    $block
                }
                {
                    type P = le::I64;
                    type N = i64;
                    $block
                }
                {
                    type P = le::I128;
                    type N = i128;
                    $block
                }
                {
                    type P = be::U16;
                    type N = u16;
                    $block
                }
                {
                    type P = be::U32;
                    type N = u32;
                    $block
                }
                {
                    type P = be::U64;
                    type N = u64;
                    $block
                }
                {
                    type P = be::U128;
                    type N = u128;
                    $block
                }
                {
                    type P = be::I16;
                    type N = i16;
                    $block
                }
                {
                    type P = be::I32;
                    type N = i32;
                    $block
                }
                {
                    type P = be::I64;
                    type N = i64;
                    $block
                }
                {
                    type P = be::I128;
                    type N = i128;
                    $block
                }
            }
        };
    }

    #[test]
    fn zero_const() {
        for_each_native!({
            assert_eq!(0, P::ZERO.to_native());
        });
    }

    #[test]
    fn one_const() {
        for_each_native!({
            assert_eq!(1, P::ONE.to_native());
        });
    }

    #[test]
    fn min_const() {
        for_each_native!({
            assert_eq!(N::MIN, P::MIN.to_native());
        });
    }

    #[test]
    fn max_const() {
        for_each_native!({
            assert_eq!(N::MAX, P::MAX.to_native());
        });
    }

    #[test]
    fn full_width_conversions_preserve_high_bits() {
        let unsigned = u128::MAX - 0x1234;
        let little: le::U128 = unsigned.into();
        let big: be::U128 = little.into();
        assert_eq!(little.to_array(), unsigned.to_le_bytes());
        assert_eq!(big.to_array(), unsigned.to_be_bytes());
        assert_eq!(<u128 as From<_>>::from(big), unsigned);
        assert_eq!(le::U128::from_u128(unsigned), Some(little));
        assert_eq!(little.to_u128(), Some(unsigned));
        assert_eq!(little.to_i128(), None);
        assert_eq!(big.to_u64(), None);
        assert_eq!(little.to_f64(), unsigned.to_f64());

        let signed = i128::MIN + 0x1234;
        let big: be::I128 = signed.into();
        let little: le::I128 = big.into();
        assert_eq!(big.to_array(), signed.to_be_bytes());
        assert_eq!(little.to_array(), signed.to_le_bytes());
        assert_eq!(<i128 as From<_>>::from(little), signed);
        assert_eq!(be::I128::from_i128(signed), Some(big));
        assert_eq!(little.to_i128(), Some(signed));
        assert_eq!(little.to_u128(), None);
        assert_eq!(big.to_i64(), None);
        assert_eq!(big.to_f32(), signed.to_f32());
        assert_eq!(le::I128::from_f64(i128::MIN as f64), Some(le::I128::MIN));
    }

    #[test]
    fn extend() {
        assert_eq!(le::U16::from_native(12345).extend::<4>(), le::U32::from_native(12345));
        assert_eq!(le::I16::from_native(12345).extend::<4>(), le::I32::from_native(12345));
        assert_eq!(le::I16::from_native(-12345).extend::<4>(), le::I32::from_native(-12345));
        assert_eq!(be::U16::from_native(12345).extend::<4>(), be::U32::from_native(12345));
        assert_eq!(be::I16::from_native(12345).extend::<4>(), be::I32::from_native(12345));
        assert_eq!(be::I16::from_native(-12345).extend::<4>(), be::I32::from_native(-12345));
    }

    #[test]
    fn truncate() {
        assert_eq!(
            le::U32::from_native(12345).truncate_unchecked::<2>(),
            le::U16::from_native(12345)
        );
        assert_eq!(
            le::I32::from_native(12345).truncate_unchecked::<2>(),
            le::I16::from_native(12345)
        );
        assert_eq!(
            le::I32::from_native(-12345).truncate_unchecked::<2>(),
            le::I16::from_native(-12345)
        );
        assert_eq!(
            be::U32::from_native(12345).truncate_unchecked::<2>(),
            be::U16::from_native(12345)
        );
        assert_eq!(
            be::I32::from_native(12345).truncate_unchecked::<2>(),
            be::I16::from_native(12345)
        );
        assert_eq!(
            be::I32::from_native(-12345).truncate_unchecked::<2>(),
            be::I16::from_native(-12345)
        );
    }

    #[test]
    fn cmp_eq() {
        for_each_type!((le::U16, le::I16, be::U16, be::I16), {
            assert_eq!(T::ZERO, T::ZERO);
            assert_eq!(T::ONE, T::ONE);
            assert_eq!(T::MAX, T::MAX);
            assert_eq!(T::MIN, T::MIN);
        });
    }

    #[test]
    fn cmp() {
        for_each_type!((le::U16, be::U16), {
            assert!(T::from_native(0x0000) < T::from_native(0x0001));
            assert!(T::from_native(0x0001) < T::from_native(0x0100));
            assert!(T::from_native(0xfffe) < T::from_native(0xffff));
        });
        for_each_type!((le::I16, be::I16), {
            assert!(T::from_native(0x0000) < T::from_native(0x0001));
            assert!(T::from_native(0x0001) < T::from_native(0x0100));
            assert!(T::from_native(0x7ffe) < T::from_native(0x7fff));
            assert!(T::from_native(-1) < T::from_native(0));
            assert!(T::from_native(-2) < T::from_native(-1));
            assert!(T::MIN < T::MAX);
            assert!(T::MIN < T::ZERO);
            assert!(T::ZERO < T::MAX);
        });
    }

    #[test]
    fn truncate_saturating() {
        assert_eq!(
            le::U32::from_native(0xffff0000).truncate_saturating::<2>(),
            le::U16::from_native(0xffff)
        );
        assert_eq!(
            le::I32::from_native(0x7fff0000).truncate_saturating::<2>(),
            le::I16::from_native(0x7fff)
        );
        assert_eq!(
            le::I32::from_native(-0x80000000).truncate_saturating::<2>(),
            le::I16::from_native(-0x8000)
        );
    }
}
