mod context;
mod info;
mod items;
mod utils;

use context::{AssocIdents, Context};
use info::Info;

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{format_ident, quote};
use syn::{ext::IdentExt, parse_macro_input, Attribute, Data, DeriveInput, Error, Ident};

// The generated validators and pointer casts rely on the exact definition seen
// here, including the field order and the sequence of discriminants.
fn check_layout(info: &Info, input: &DeriveInput) -> syn::Result<Option<usize>> {
    fn check_attrs(attrs: &[Attribute]) -> syn::Result<()> {
        for attr in attrs {
            if let Some(name) = attr.path.get_ident() {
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
    if let Some(name) = &info.wire_repr {
        if info.wire {
            return Err(Error::new_spanned(name, "wire and wire_repr are mutually exclusive"));
        }
        if !info.sized || !matches!(input.data, Data::Enum(_)) {
            return Err(Error::new_spanned(name, "wire_repr requires a sized enum"));
        }
    }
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
            let needs_default = info.default && (!info.sized || (info.wire && !fieldless));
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
                    for attr in variant.attrs.iter().filter(|a| a.path.is_ident("default")) {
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

/// Attribute macro that creates a flat type from `struct` or `enum` declaration.
///
/// # Usage examples
///
/// ```rust_no_check
/// #[flatty::flat(sized = false)]
/// struct ... { ... }
/// ```
///
/// or
///
/// ```rust_no_check
/// #[flatty::flat(sized = false, tag_type = "u32")]
/// enum ... { ... }
/// ```
///
/// # Arguments
///
/// + `sized: bool`, optional, `true` by default. Whether structure is sized or not.
/// + `tag_type: str`, for `enum` declaration only, optional, `"u8"` by default.
///   The type used for enum variant index. Possible values: `"u8"`, `"u16"`, `"u32"`.
/// + `default: bool`, optional, `false` by default. Whether to create default constructors (see `FlatDefault`).
///
/// The following flags default to `false` and can be combined.
///
/// + `as_bytes = true` implements `AsBytes`. All fields must implement `AsBytes`.
///   Sized structs must have no padding. For native sized enums each variant
///   must fill the whole representation. Use `wire = true` for generic payloads.
///   Generic and dynamically sized structs with multiple fields require
///   `Unaligned` fields to rule out gaps.
/// + `unaligned = true` implements `Unaligned`, requiring byte-aligned fields and a `u8` tag.
/// + `portable = true` implements `Portable`, requiring platform-independent fields and a
///   `u8` tag. The representation may contain padding or inactive payload bytes.
/// + `wire = true` enables all three properties. Payload enums use private
///   storage and generated `Init`, `Ref` and `Mut` types. A sized wire enum
///   reserves enough space for its largest variant and initializes spare
///   bytes to zero. `Enum::new(init)` builds a value by emplacing it in that
///   storage. Fieldless enums keep their native variants.
/// + `wire_repr = "Name"` keeps a native sized enum and generates a separate
///   fixed-width `Wire` type with `From` conversions in both directions.
///   The original enum implements `Portable` and `Unaligned`. Its payload
///   fields must implement `Copy + Wire` for the conversions.
#[proc_macro_attribute]
pub fn flat(attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut ctx = Context {
        info: parse_macro_input!(attr as Info),
        idents: AssocIdents::default(),
        c_like_enum: None,
        default_variant: None,
    };
    let mut input = parse_macro_input!(item as DeriveInput);
    let sized_wire_enum =
        ctx.info.wire && ctx.info.sized && matches!(input.data, Data::Enum(_)) && !items::enum_::is_c_like(&input);
    let mut derives = items::wire_value::Derives::default();
    if sized_wire_enum {
        derives = match items::wire_value::prepare(&mut ctx, &mut input) {
            Ok(derives) => derives,
            Err(error) => return error.into_compile_error().into(),
        };
    }
    ctx.default_variant = match check_layout(&ctx.info, &input) {
        Ok(default) => default,
        Err(error) => return error.into_compile_error().into(),
    };

    match &input.data {
        Data::Struct(_) => {}
        Data::Enum(_) => {
            if ctx.info.tag_type.is_none() {
                ctx.info.tag_type = Some(Ident::new("u8", Span::call_site()));
            }
            if items::enum_::is_c_like(&input) {
                ctx.c_like_enum = Some(true);
                ctx.idents.tag = Some(input.ident.clone());
            } else {
                ctx.c_like_enum = Some(false);
                ctx.idents.tag = Some(format_ident!("{}Tag", input.ident));
            };
            if !ctx.info.sized || sized_wire_enum {
                ctx.idents.ref_ = Some(format_ident!("{}Ref", input.ident));
                ctx.idents.mut_ = Some(format_ident!("{}Mut", input.ident));
            }
        }
        Data::Union(_) => unimplemented!(),
    };
    if !ctx.info.sized {
        ctx.idents.align_as = Some(format_ident!("{}AlignAs", input.ident));
    }
    if !ctx.info.sized || sized_wire_enum {
        ctx.idents.init = Some(format_ident!("{}Init", input.ident));
    }

    let specific = match &input.data {
        Data::Struct(_) => {
            if ctx.info.sized {
                let derive_default = if ctx.info.default {
                    quote! { #[derive(Default)] }
                } else {
                    quote! {}
                };

                quote! {
                    #derive_default
                    #[repr(C)]
                    #input
                }
            } else {
                let align_as_struct = items::align_as::struct_(&ctx, &input);
                let init_struct = items::init::struct_(&ctx, &input);

                let init_impl = items::init::impl_(&ctx, &input);

                let base_impl = items::base::impl_(&ctx, &input);
                let default_impl = if ctx.info.default {
                    items::init::impl_default(&ctx, &input)
                } else {
                    quote! {}
                };

                quote! {
                    #[repr(C)]
                    #input

                    #align_as_struct
                    #init_struct

                    #init_impl

                    #base_impl
                    #default_impl
                }
            }
        }
        Data::Enum(_) => {
            if ctx.info.sized && !sized_wire_enum {
                let tag_type = ctx.info.tag_type.as_ref().unwrap();
                let derive_default = if ctx.info.default {
                    quote! { #[derive(Default)] }
                } else {
                    quote! {}
                };
                let (repr, tag_struct) = if !ctx.c_like_enum.unwrap() {
                    (quote! { #[repr(C, #tag_type)] }, items::tag::struct_(&ctx, &input, true))
                } else {
                    (quote! { #[repr(#tag_type)] }, quote! {})
                };

                quote! {
                    #derive_default
                    #repr
                    #input

                    #tag_struct
                }
            } else {
                let struct_ = if sized_wire_enum {
                    items::sized_enum::struct_(&ctx, &input)
                } else {
                    items::unsized_enum::struct_(&ctx, &input)
                };
                let align_as_struct = (!ctx.info.sized).then(|| items::align_as::struct_(&ctx, &input));
                let tag_struct = items::tag::struct_(&ctx, &input, false);
                let ref_struct = items::enum_::ref_struct(&ctx, &input);
                let view_attrs = derives.view_attrs();
                let mut_struct = items::enum_::mut_struct(&ctx, &input);
                let init_struct = items::init::struct_(&ctx, &input);

                let tag_impl = items::tag::impl_(&ctx, &input);
                let ref_impl = items::enum_::ref_impl(&ctx, &input);
                let mut_impl = items::enum_::mut_impl(&ctx, &input);
                let init_impl = items::init::impl_(&ctx, &input);

                let base_impl = if sized_wire_enum {
                    items::wire_value::impls(&ctx, &input, &derives)
                } else {
                    items::base::impl_(&ctx, &input)
                };
                let default_impl = (!ctx.info.sized && ctx.info.default).then(|| items::init::impl_default(&ctx, &input));

                quote! {
                    #struct_

                    #align_as_struct
                    #tag_struct
                    #view_attrs
                    #ref_struct
                    #mut_struct
                    #init_struct

                    #tag_impl
                    #ref_impl
                    #mut_impl
                    #init_impl

                    #base_impl
                    #default_impl
                }
            }
        }
        Data::Union(_) => unimplemented!(),
    };

    let base_self_impl = items::base::self_impl(&ctx, &input);
    let cast_impl = items::cast::impl_(&ctx, &input);
    let flat_impl = items::flat::impl_(&ctx, &input);
    let marker_impls = items::markers::impls(&ctx, &input);
    let wire_repr = ctx
        .info
        .wire_repr
        .as_ref()
        .map(|name| items::wire_repr::generate(&input, name));

    TokenStream::from(quote! {
        #specific

        #base_self_impl
        #cast_impl
        #flat_impl
        #marker_impls
        #wire_repr
    })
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
}
