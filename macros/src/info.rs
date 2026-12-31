use std::collections::HashMap;
use syn::{
    parse::{Error as ParseError, Parse, ParseStream},
    punctuated::Punctuated,
    spanned::Spanned,
    Ident, Lit, Meta, Token,
};

#[derive(Clone, Debug)]
pub struct Info {
    pub module: Option<Ident>,
    pub sized: bool,
    pub tag_type: Option<Ident>,
    pub wire: bool,
    pub wire_repr: Option<Ident>,
    pub as_bytes: bool,
    pub unaligned: bool,
    pub portable: bool,
    pub default: bool,
}

fn parse_lit_bool(lit: &Lit) -> Result<bool, ParseError> {
    if let Lit::Bool(lit_bool) = lit {
        Ok(lit_bool.value)
    } else {
        Err(ParseError::new(lit.span(), "keyword requires bool value"))
    }
}

fn parse_lit_ident(lit: &Lit) -> Result<Ident, ParseError> {
    if let Lit::Str(lit_str) = lit {
        lit_str.parse()
    } else {
        Err(ParseError::new(lit.span(), "str value required"))
    }
}

impl Parse for Info {
    fn parse(input: ParseStream) -> Result<Self, ParseError> {
        let items = Punctuated::<Meta, Token![,]>::parse_terminated(input)?;

        let mut params = HashMap::new();
        for meta in &items {
            let Meta::NameValue(nv) = meta else {
                return Err(ParseError::new(meta.span(), "`name = value` format required"));
            };
            let name = nv
                .path
                .get_ident()
                .ok_or_else(|| ParseError::new(nv.path.span(), "expected an argument name"))?
                .to_string();
            let syn::Expr::Lit(value) = &nv.value else {
                return Err(ParseError::new(nv.value.span(), "expected a literal"));
            };
            if params.insert(name, &value.lit).is_some() {
                return Err(ParseError::new(meta.span(), "duplicate #[flat] argument"));
            }
        }

        let module = params.remove("module").map(parse_lit_ident).transpose()?;
        let tag_type = params.remove("tag_type").map(parse_lit_ident).transpose()?;
        let wire_repr = params.remove("wire_repr").map(parse_lit_ident).transpose()?;
        let wire = params.remove("wire").map(parse_lit_bool).transpose()?.unwrap_or(false);
        let mut flag = |name: &str, default: bool| -> Result<bool, ParseError> {
            let Some(lit) = params.remove(name) else {
                return Ok(default);
            };
            let value = parse_lit_bool(lit)?;
            if wire && !value && matches!(name, "as_bytes" | "unaligned" | "portable") {
                return Err(ParseError::new(lit.span(), format!("wire = true requires {name} = true")));
            }
            if wire_repr.is_some() && !value && matches!(name, "unaligned" | "portable") {
                return Err(ParseError::new(lit.span(), format!("wire_repr requires {name} = true")));
            }
            Ok(value)
        };

        let info = Info {
            module,
            sized: flag("sized", true)?,
            tag_type,
            as_bytes: flag("as_bytes", wire)?,
            unaligned: flag("unaligned", wire || wire_repr.is_some())?,
            portable: flag("portable", wire || wire_repr.is_some())?,
            default: flag("default", false)?,
            wire,
            wire_repr,
        };

        if !params.is_empty() {
            return Err(ParseError::new(
                items.span(),
                format!("Unknown macro arguments: {:?}", params.keys().collect::<Vec<_>>()),
            ));
        }

        Ok(info)
    }
}
