use crate::{
    context,
    items::{self, enum_traits::Derives},
    utils, Context, EnumRepr, Info,
};
use proc_macro2::{Span, TokenStream};
use syn::{ext::IdentExt, Attribute, Data, DeriveInput, Error, Ident};

/// Fully checked input to code generation. A generic native wire enum
/// additionally needs rustc to unify corresponding variant fields.
pub struct Analysis {
    pub ctx: Context,
    pub input: DeriveInput,
    pub derives: Derives,
    pub field_pattern: Option<TokenStream>,
}

pub fn analyze(info: Info, mut input: DeriveInput) -> syn::Result<Analysis> {
    utils::generic::resolve_self(&mut input);
    let mut ctx = Context {
        module: info.module.clone().unwrap_or_else(|| context::module_name(&input.ident)),
        info,
        enum_repr: None,
        default_variant: None,
    };
    let payload = matches!(input.data, Data::Enum(_)) && !items::enum_::is_c_like(&input);
    let derives = if payload {
        items::enum_traits::prepare(&mut ctx, &mut input)?
    } else {
        Derives::default()
    };
    ctx.default_variant = check_layout(&ctx.info, &input)?;
    let mut field_pattern = None;
    if let Data::Enum(data) = &mut input.data {
        ctx.info.tag_type.get_or_insert_with(|| Ident::new("u8", Span::call_site()));
        ctx.enum_repr = Some(if !payload {
            EnumRepr::Fieldless
        } else if !ctx.info.sized {
            EnumRepr::Stored
        } else if !ctx.info.wire {
            EnumRepr::Native
        } else if let Some(pattern) = items::enum_::matching_fields(data) {
            // Concrete types have AsBytes assertions against the real layout.
            if !input.generics.params.is_empty() && data.variants.len() > 1 {
                field_pattern = Some(pattern);
            }
            EnumRepr::Native
        } else {
            EnumRepr::Stored
        });
        if ctx.default_variant.is_some() {
            for variant in &mut data.variants {
                variant.attrs.retain(|a| !a.path().is_ident("default"));
            }
        }
    }
    Ok(Analysis {
        ctx,
        input,
        derives,
        field_pattern,
    })
}

// The generated validators and pointer casts rely on the exact definition seen
// here, including the field order and the sequence of discriminants.
fn check_layout(info: &Info, input: &DeriveInput) -> syn::Result<Option<usize>> {
    fn check_attrs(attrs: &[Attribute]) -> syn::Result<()> {
        for attr in attrs {
            if let Some(name) = attr.path().get_ident() {
                match name.unraw().to_string().as_str() {
                    "repr" => return Err(Error::new_spanned(attr, "#[flat] sets the representation")),
                    "cfg" | "cfg_attr" => {
                        return Err(Error::new_spanned(attr, "conditional layout is unsupported by #[flat]"))
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    check_attrs(&input.attrs)?;
    let mut default = None;
    match &input.data {
        Data::Struct(data) => {
            if let Some(tag) = &info.tag_type {
                return Err(Error::new_spanned(tag, "tag_type requires an enum"));
            }
            if !info.sized && data.fields.is_empty() {
                return Err(Error::new_spanned(&input.ident, "an unsized struct needs a trailing field"));
            }
            for field in &data.fields {
                check_attrs(&field.attrs)?;
            }
        }
        Data::Enum(data) => {
            let fieldless = items::enum_::is_c_like(input);
            let needs_default = info.default && !fieldless;
            if !info.sized && fieldless {
                return Err(Error::new_spanned(&input.ident, "an unsized enum needs a payload variant"));
            }
            if let Some(tag) = &info.tag_type {
                if !matches!(tag.to_string().as_str(), "u8" | "u16" | "u32") {
                    return Err(Error::new_spanned(tag, "expected u8, u16 or u32"));
                }
                if (info.portable || info.unaligned) && tag != "u8" {
                    return Err(Error::new_spanned(tag, "portable or unaligned enums require a u8 tag"));
                }
            }
            if info.as_bytes && !info.wire && info.sized && !input.generics.params.is_empty() && !fieldless {
                return Err(Error::new_spanned(
                    &input.generics,
                    "cannot prove that every variant of a generic sized enum initializes all bytes",
                ));
            }
            for (index, variant) in data.variants.iter().enumerate() {
                check_attrs(&variant.attrs)?;
                if needs_default {
                    for attr in variant.attrs.iter().filter(|a| a.path().is_ident("default")) {
                        if default.replace(index).is_some() {
                            return Err(Error::new_spanned(attr, "only one #[default] variant is allowed"));
                        }
                    }
                }
                if let Some((_, value)) = &variant.discriminant {
                    return Err(Error::new_spanned(value, "#[flat] requires implicit discriminants"));
                }
                for field in &variant.fields {
                    check_attrs(&field.attrs)?;
                }
            }
            if needs_default && default.is_none() {
                return Err(Error::new_spanned(
                    &input.ident,
                    "default = true requires a #[default] variant",
                ));
            }
        }
        Data::Union(_) => return Err(Error::new_spanned(input, "#[flat] does not support unions")),
    }
    Ok(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn diagnose_invalid_shapes_before_generating_layouts() {
        let unsized_info: Info = parse_quote!(sized = false);
        let tag_info: Info = parse_quote!(tag_type = "u16");
        for (info, item, expected) in [
            (
                &tag_info,
                parse_quote!(
                    struct S(u8);
                ),
                "tag_type requires an enum",
            ),
            (
                &unsized_info,
                parse_quote!(
                    struct Empty;
                ),
                "an unsized struct needs a trailing field",
            ),
            (
                &unsized_info,
                parse_quote!(
                    enum E {
                        A,
                        B,
                    }
                ),
                "an unsized enum needs a payload variant",
            ),
        ] {
            assert_eq!(check_layout(info, &item).unwrap_err().to_string(), expected);
        }
    }

    #[test]
    fn require_one_default_variant_for_unsized_enum_defaults() {
        let info: Info = parse_quote!(sized = false, default = true);
        let missing = parse_quote!(
            enum E {
                A,
                B(u8),
            }
        );
        let duplicate = parse_quote!(
            enum E {
                #[default]
                A,
                #[default]
                B(u8),
            }
        );
        let valid = parse_quote!(
            enum E {
                A,
                #[default]
                B(u8),
            }
        );
        assert_eq!(
            check_layout(&info, &missing).unwrap_err().to_string(),
            "default = true requires a #[default] variant"
        );
        assert_eq!(
            check_layout(&info, &duplicate).unwrap_err().to_string(),
            "only one #[default] variant is allowed"
        );
        assert_eq!(check_layout(&info, &valid).unwrap(), Some(1));
    }

    #[test]
    fn only_generic_native_wire_variants_need_a_type_check() {
        for (input, repr, check_fields) in [
            (
                parse_quote!(
                    enum Kind {
                        A,
                        B,
                    }
                ),
                EnumRepr::Fieldless,
                false,
            ),
            (
                parse_quote!(
                    enum OptionValue<T> {
                        A,
                        B(T),
                    }
                ),
                EnumRepr::Stored,
                false,
            ),
            (
                parse_quote!(
                    enum Value<T> {
                        A(T, u8),
                        B { id: u8, value: T },
                    }
                ),
                EnumRepr::Native,
                true,
            ),
            (
                parse_quote!(
                    enum Single<T> {
                        A(T),
                    }
                ),
                EnumRepr::Native,
                false,
            ),
            (
                parse_quote!(
                    enum Pair {
                        A(u8),
                        B(u8),
                    }
                ),
                EnumRepr::Native,
                false,
            ),
        ] {
            let analysis = analyze(parse_quote!(wire = true), input).unwrap();
            assert_eq!(analysis.ctx.enum_repr, Some(repr));
            assert_eq!(analysis.field_pattern.is_some(), check_fields);
        }
    }
}
