use crate::Info;
use proc_macro2::Ident;

#[derive(Clone, Debug)]
pub struct AssocIdents {
    pub align_as: Ident,
    pub tag: Ident,
    pub ref_: Ident,
    pub mut_: Ident,
    pub init: Ident,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EnumRepr {
    Fieldless,
    Native,
    Stored,
}

#[derive(Clone, Debug)]
pub struct Context {
    pub info: Info,
    pub idents: AssocIdents,
    pub enum_repr: Option<EnumRepr>,
    pub default_variant: Option<usize>,
}

impl Context {
    pub fn fieldless(&self) -> bool {
        self.enum_repr == Some(EnumRepr::Fieldless)
    }

    pub fn stored(&self) -> bool {
        self.enum_repr == Some(EnumRepr::Stored)
    }
}
