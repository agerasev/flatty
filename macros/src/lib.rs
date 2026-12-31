mod context;
mod info;
mod items;
mod utils;

use context::{AssocIdents, Context};
use info::Info;

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::{ext::IdentExt, parse_macro_input, Attribute, Data, DeriveInput, Error, Ident};

// The generated validators and pointer casts rely on the exact definition seen
// here, including the field order and the sequence of discriminants.
fn check_layout(info: &Info, input: &DeriveInput) -> syn::Result<()> {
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
    match &input.data {
        Data::Struct(data) => {
            for field in &data.fields {
                check_attrs(&field.attrs)?;
            }
        }
        Data::Enum(data) => {
            if let Some(tag) = &info.tag_type {
                if !matches!(tag.to_string().as_str(), "u8" | "u16" | "u32") {
                    return Err(Error::new_spanned(tag, "expected u8, u16 or u32"));
                }
                if (info.portable || info.unaligned) && tag != "u8" {
                    return Err(Error::new_spanned(tag, "portable or unaligned enums require a u8 tag"));
                }
            }
            if info.as_bytes && info.sized && !input.generics.params.is_empty() && !items::enum_::is_c_like(input) {
                return Err(Error::new_spanned(
                    &input.generics,
                    "cannot prove that every variant of a generic sized enum initializes all bytes",
                ));
            }
            for variant in &data.variants {
                check_attrs(&variant.attrs)?;
                if let Some((_, value)) = &variant.discriminant {
                    return Err(Error::new_spanned(value, "#[flat] requires implicit discriminants"));
                }
                for field in &variant.fields {
                    check_attrs(&field.attrs)?;
                }
            }
        }
        Data::Union(_) => return Err(Error::new_spanned(input, "#[flat] does not support unions")),
    }
    Ok(())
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
///   Sized structs must have no padding. Every variant of a sized enum must fill
///   the whole representation. Generic sized enums with payloads are unsupported.
///   Generic and dynamically sized structs with multiple fields require
///   `Unaligned` fields to rule out gaps.
/// + `unaligned = true` implements `Unaligned`, requiring byte-aligned fields and a `u8` tag.
/// + `portable = true` implements `Portable`, requiring platform-independent fields and a
///   `u8` tag. The representation may contain padding or inactive payload bytes.
/// + `wire = true` enables all three flags, satisfying the blanket `Wire` implementation.
#[proc_macro_attribute]
pub fn flat(attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut ctx = Context {
        info: parse_macro_input!(attr as Info),
        idents: AssocIdents::default(),
        c_like_enum: None,
    };
    let input = parse_macro_input!(item as DeriveInput);
    if let Err(error) = check_layout(&ctx.info, &input) {
        return error.into_compile_error().into();
    }

    match &input.data {
        Data::Struct(_) => {
            assert!(ctx.info.tag_type.is_none(), "`tag_type` is not allowed for `struct`",);
        }
        Data::Enum(_) => {
            if ctx.info.tag_type.is_none() {
                ctx.info.tag_type = Some(Ident::new("u8", Span::call_site()));
            }
            if items::enum_::is_c_like(&input) {
                ctx.c_like_enum = Some(true);
                ctx.idents.tag = Some(input.ident.clone());
            } else {
                ctx.c_like_enum = Some(false);
                ctx.idents.tag = Some(Ident::new(&format!("{}Tag", input.ident), input.ident.span()));
            };
            if !ctx.info.sized {
                ctx.idents.ref_ = Some(Ident::new(&format!("{}Ref", input.ident), input.ident.span()));
                ctx.idents.mut_ = Some(Ident::new(&format!("{}Mut", input.ident), input.ident.span()));
            }
        }
        Data::Union(_) => unimplemented!(),
    };
    if !ctx.info.sized {
        ctx.idents.align_as = Some(Ident::new(&format!("{}AlignAs", input.ident), input.ident.span()));
        ctx.idents.init = Some(Ident::new(&format!("{}Init", input.ident), input.ident.span()));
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
                let unsized_impl = items::unsized_::impl_(&ctx, &input);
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
                    #unsized_impl
                    #default_impl
                }
            }
        }
        Data::Enum(_) => {
            if ctx.info.sized {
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
                assert!(!ctx.c_like_enum.unwrap(), "C-like enums cannot be unsized");

                let struct_ = items::unsized_enum::struct_(&ctx, &input);
                let align_as_struct = items::align_as::struct_(&ctx, &input);
                let tag_struct = items::tag::struct_(&ctx, &input, false);
                let ref_struct = items::unsized_enum::ref_struct(&ctx, &input);
                let mut_struct = items::unsized_enum::mut_struct(&ctx, &input);
                let init_struct = items::init::struct_(&ctx, &input);

                let tag_impl = items::tag::impl_(&ctx, &input);
                let ref_impl = items::unsized_enum::ref_impl(&ctx, &input);
                let mut_impl = items::unsized_enum::mut_impl(&ctx, &input);
                let init_impl = items::init::impl_(&ctx, &input);

                let base_impl = items::base::impl_(&ctx, &input);
                let unsized_impl = items::unsized_::impl_(&ctx, &input);
                let default_impl = if ctx.info.default {
                    items::init::impl_default(&ctx, &input)
                } else {
                    quote! {}
                };

                quote! {
                    #struct_

                    #align_as_struct
                    #tag_struct
                    #ref_struct
                    #mut_struct
                    #init_struct

                    #tag_impl
                    #ref_impl
                    #mut_impl
                    #init_impl

                    #base_impl
                    #unsized_impl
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

    TokenStream::from(quote! {
        #specific

        #base_self_impl
        #cast_impl
        #flat_impl
        #marker_impls
    })
}
