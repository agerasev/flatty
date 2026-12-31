use crate::Info;
use convert_case::{Case, Casing};
use syn::{ext::IdentExt, parse_quote, Ident, Visibility};

pub fn module_name(ident: &Ident) -> Ident {
    let name = ident.unraw().to_string().to_case(Case::Snake);
    if name != "gen" && syn::parse_str::<Ident>(&name).is_ok() {
        Ident::new(&name, ident.span())
    } else if syn::parse_str::<Ident>(&format!("r#{name}")).is_ok() {
        Ident::new_raw(&name, ident.span())
    } else {
        // A path keyword or a leading digit after case conversion.
        Ident::new(&format!("flat_{name}"), ident.span())
    }
}

/// Preserve access from exactly the original scope after moving an item
/// one module deeper. Paths rooted at `crate` already have the right meaning.
pub fn in_child(vis: &Visibility) -> Visibility {
    match vis {
        Visibility::Inherited => parse_quote!(pub(super)),
        Visibility::Restricted(r) if r.path.is_ident("self") => parse_quote!(pub(super)),
        Visibility::Restricted(r) if r.path.segments[0].ident == "super" => {
            let path = &r.path;
            parse_quote!(pub(in super::#path))
        }
        _ => vis.clone(),
    }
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
    pub module: Ident,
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
