mod context;
mod info;
mod items;
mod utils;

use context::{Context, EnumRepr};
use info::Info;

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::{ext::IdentExt, parse_macro_input, Attribute, Data, DeriveInput, Error, Ident};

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

/// Attribute macro that creates a flat type from `struct` or `enum` declaration.
///
/// A type named `Packet` gets a `packet` module with the same visibility.
/// Each field of `packet::Init` accepts its own emplacer. Sized types support
/// `FlatLayout::from_init`. Enums also provide `packet::init::Variant` for
/// each variant and implement `FlatEnum` with `tag()`, `view()` and `view_mut()`.
/// Use `packet::Tag`, `packet::Ref` and `packet::Mut` to match their results.
/// Flat types cannot implement `Drop`. Unsized enums support `Debug`, `PartialEq`,
/// `Eq`, `Hash`, `PartialOrd` and `Ord` derives through the active variant's view.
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
/// + `module = "name"` overrides the default snake_case helper module name.
/// + `sized: bool`, optional, `true` by default. Whether structure is sized or not.
/// + `tag_type: str`, for `enum` declaration only, optional, `"u8"` by default.
///   The type used for enum variant index. Possible values: `"u8"`, `"u16"`, `"u32"`.
/// + `default = true` implements `Default` for sized types and `FlatDefault`
///   with a named `packet::DefaultInit` emplacer for unsized types. On an enum
///   mark one variant with `#[default]`. Only its fields need defaults.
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
/// + `wire = true` enables all three properties. Sized enums keep native
///   variants when the declared field types and counts match across variants,
///   ignoring field names and order. This includes single-variant and fieldless
///   enums. Other sized wire enums use private storage for the largest
///   variant and initialize spare bytes to zero.
/// + `wire_repr = "Name"` keeps a native sized enum and generates a separate
///   fixed-width `Wire` type with `From` conversions in both directions.
///   The original enum implements `Portable` and `Unaligned`. Its payload
///   fields must implement `Copy + Wire` for the conversions.
#[proc_macro_attribute]
pub fn flat(attr: TokenStream, item: TokenStream) -> TokenStream {
    let info = parse_macro_input!(attr as Info);
    let mut input = parse_macro_input!(item as DeriveInput);
    utils::generic::resolve_self(&mut input);
    let ident = input.ident.clone();
    let mut ctx = Context {
        module: info.module.clone().unwrap_or_else(|| context::module_name(&ident)),
        info,
        enum_repr: None,
        default_variant: None,
    };
    let mut derives = items::wire_value::Derives::default();
    let mut proof = quote! {};
    let payload_enum = matches!(input.data, Data::Enum(_)) && !items::enum_::is_c_like(&input);
    if payload_enum {
        derives = match items::wire_value::prepare(&mut ctx, &mut input) {
            Ok(derives) => derives,
            Err(error) => return error.into_compile_error().into(),
        };
    }
    ctx.default_variant = match check_layout(&ctx.info, &input) {
        Ok(default) => default,
        Err(error) => return error.into_compile_error().into(),
    };
    if let Data::Enum(data) = &mut input.data {
        ctx.info.tag_type.get_or_insert_with(|| Ident::new("u8", Span::call_site()));
        ctx.enum_repr = Some(if !ctx.info.sized {
            EnumRepr::Stored
        } else if data.variants.iter().all(|v| v.fields.is_empty()) {
            EnumRepr::Fieldless
        } else if !ctx.info.wire {
            EnumRepr::Native
        } else if let Some(pattern) = items::enum_::matching_fields(data) {
            // Syntactic equality only selects a candidate. For concrete
            // types the AsBytes assertions check the real target layout.
            // For generics rustc must unify every corresponding binding.
            if !input.generics.params.is_empty() && data.variants.len() > 1 {
                let (params, args, bounds) = input.generics.split_for_impl();
                proof = quote! {
                    impl #params #ident #args #bounds {
                        #[allow(dead_code)]
                        fn __flatty_check_fields(&self) {
                            let (#pattern) = self;
                        }
                    }
                };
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

    let derive_default = (ctx.info.sized && ctx.info.default && !payload_enum).then(|| quote!(#[derive(Default)]));
    let (definition, storage) = match ctx.enum_repr {
        None => (quote! { #derive_default #[repr(C)] #input }, quote! {}),
        Some(EnumRepr::Stored) if ctx.info.sized => items::sized_enum::struct_(&ctx, &input),
        Some(EnumRepr::Stored) => items::unsized_enum::struct_(&ctx, &input),
        Some(_) => {
            let tag = ctx.info.tag_type.as_ref().unwrap();
            let repr = if ctx.fieldless() { quote!(#tag) } else { quote!(C, #tag) };
            (quote! { #derive_default #[repr(#repr)] #input }, quote! {})
        }
    };
    let module = &ctx.module;
    let vis = &input.vis;
    let enum_items = ctx.enum_repr.map(|_| {
        let tag = items::tag::struct_(&ctx, &input);
        let views = items::enum_::views(&ctx, &input, &derives);
        quote! { #tag #views }
    });
    let enum_impl = ctx.enum_repr.map(|_| items::enum_::impl_(&ctx, &input));
    let init_struct = items::init::struct_(&input);
    let default_struct = (!ctx.info.sized && ctx.info.default).then(|| items::init::default_struct(&input));
    let init_impl = items::init::impl_(&ctx, &input);
    let enum_traits = payload_enum.then(|| items::wire_value::impls(&ctx, &input, &derives));
    let unsized_layout = (!ctx.info.sized).then(|| {
        let align = items::align_as::struct_(&ctx, &input);
        let base = items::base::impl_(&ctx, &input);
        let default = ctx.info.default.then(|| items::init::impl_default(&ctx, &input));
        // The layout helper may contain private field types. Keep those
        // inside its definition, outside the public associated type arguments.
        quote! {
            const _: () = { #align #base };
            #default
        }
    });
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
        #definition
        #proof
        #vis mod #module {
            #storage
            #enum_items
            #init_struct
            #default_struct
        }
        #enum_impl
        #init_impl
        #enum_traits
        #unsized_layout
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
