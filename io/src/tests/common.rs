use flatty::{
    flat,
    portable::le::{I32, U16},
    FlatVec,
};

#[flat(sized = false, default = true, portable = true)]
pub enum TestMsg {
    #[default]
    A,
    B(I32),
    C(FlatVec<I32, U16>),
}

pub const MAX_SIZE: usize = 36;
