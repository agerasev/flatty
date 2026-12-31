use crate::{impl_traits_for_native, AsBytes, Portable, Unaligned};
use core::mem::MaybeUninit;
use core::{
    cmp::{Ordering, PartialOrd},
    ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Rem, RemAssign, Sub, SubAssign},
};
use flatty_base::{
    error::Error,
    traits::{Flat, FlatValidate},
};
use num_traits::{Bounded, FromPrimitive, Num, NumCast, One, ToPrimitive, Zero};

/// Byte-aligned floating-point number with explicit endianness.
/// Comparisons follow native floating-point semantics. Compare the values
/// returned by [`Self::to_array`] for bitwise equality.
///
/// Parameters:
/// + `BE`: Endianness. `false` => little-endian, `true` => big-endian.
/// + `N`: Width in bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Float<const BE: bool, const N: usize> {
    bytes: [u8; N],
}

impl<const BE: bool, const N: usize> Default for Float<BE, N> {
    fn default() -> Self {
        Self { bytes: [0; N] }
    }
}

impl<const BE: bool, const N: usize> Float<BE, N> {
    pub const fn from_array(bytes: [u8; N]) -> Self {
        Self { bytes }
    }
    pub const fn to_array(self) -> [u8; N] {
        self.bytes
    }
}

unsafe impl<const BE: bool, const N: usize> FlatValidate for Float<BE, N> {
    unsafe fn validate_unchecked(_: &[MaybeUninit<u8>]) -> Result<(), Error> {
        Ok(())
    }
}

unsafe impl<const BE: bool, const N: usize> Flat for Float<BE, N> {}

unsafe impl<const BE: bool, const N: usize> AsBytes for Float<BE, N> {}
unsafe impl<const BE: bool, const N: usize> Unaligned for Float<BE, N> {}
unsafe impl<const BE: bool, const N: usize> Portable for Float<BE, N> {}

macro_rules! derive_float {
    ($self:ty, $native:ty, $from_bytes:ident, $to_bytes:ident$(,)?) => {
        impl $self {
            fn from_native(n: $native) -> Self {
                Float::from_array(n.$to_bytes())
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
        }
        impl FromPrimitive for $self {
            fn from_u64(n: u64) -> Option<Self> {
                Some(Self::from_native(<$native>::from_u64(n)?))
            }
            fn from_i64(n: i64) -> Option<Self> {
                Some(Self::from_native(<$native>::from_i64(n)?))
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
                Self::from_native(<$native>::MIN)
            }
            fn max_value() -> Self {
                Self::from_native(<$native>::MAX)
            }
        }

        impl One for $self {
            fn one() -> Self {
                Self::from_native(<$native>::one())
            }
        }
        impl Zero for $self {
            fn zero() -> Self {
                Self::from_native(<$native>::zero())
            }
            fn is_zero(&self) -> bool {
                self.to_native().is_zero()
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
        impl Neg for $self {
            type Output = Self;
            fn neg(self) -> Self::Output {
                Self::from_native(-self.to_native())
            }
        }

        impl PartialEq for $self {
            fn eq(&self, other: &Self) -> bool {
                self.to_native() == other.to_native()
            }
        }

        impl PartialOrd for $self {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                self.to_native().partial_cmp(&other.to_native())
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
    };
}

macro_rules! derive_le_float {
    ($self:ty, $native:ty $(,)?) => {
        derive_float!($self, $native, from_le_bytes, to_le_bytes);
    };
}

macro_rules! derive_be_float {
    ($self:ty, $native:ty $(,)?) => {
        derive_float!($self, $native, from_be_bytes, to_be_bytes);
    };
}

derive_le_float!(Float<false, 4>, f32);
derive_le_float!(Float<false, 8>, f64);

derive_be_float!(Float<true, 4>, f32);
derive_be_float!(Float<true, 8>, f64);

pub mod le {
    pub type Float<const N: usize> = super::Float<false, N>;

    pub type F32 = Float<4>;
    pub type F64 = Float<8>;
}

pub mod be {
    pub type Float<const N: usize> = super::Float<true, N>;

    pub type F32 = Float<4>;
    pub type F64 = Float<8>;
}
