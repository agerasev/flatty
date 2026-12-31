use crate::{
    context,
    items::{base::member, enum_::matching_fields},
    utils::generic,
};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{parse_quote, Attribute, Data, DeriveInput, Error, Fields, Generics, LitStr, Type};

fn companion_name(input: &DeriveInput) -> syn::Result<Ident> {
    let mut name = None;
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("wire")) {
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("name") {
                return Err(meta.error("expected name = \"WireType\""));
            }
            if name.is_some() {
                return Err(meta.error("duplicate wire representation name"));
            }
            name = Some(meta.value()?.parse::<LitStr>()?.parse()?);
            Ok(())
        })?;
    }
    Ok(name.unwrap_or_else(|| format_ident!("Wire{}", input.ident)))
}

fn check_attrs(attrs: &[Attribute]) -> syn::Result<()> {
    if let Some(attr) = attrs.iter().find(|a| a.path().is_ident("wire")) {
        return Err(Error::new_spanned(attr, "#[wire(...)] belongs on the struct or enum"));
    }
    Ok(())
}

/// Only directly named primitives select an endian automatically. Explicit
/// wire fields and other Rust types use their own WireRepr, even when nested.
fn representation(ty: &mut Type, generics: &mut Generics) -> syn::Result<Type> {
    match ty {
        Type::Array(array) => {
            let item = representation(&mut array.elem, generics)?;
            let len = &array.len;
            return Ok(parse_quote!([#item; #len]));
        }
        Type::Group(g) => return representation(&mut g.elem, generics),
        Type::Paren(p) => return representation(&mut p.elem, generics),
        Type::Path(path) if path.qself.is_none() => {
            let parts = &path.path.segments;
            let primitive = parts.len() == 1
                || (parts.len() == 3
                    && (parts[0].ident == "core" || parts[0].ident == "std")
                    && parts[1].ident == "primitive");
            if primitive {
                let name = &parts.last().unwrap().ident;
                let repr: Option<Type> = match name.to_string().as_str() {
                    "bool" => Some(parse_quote!(::flatty::wire::Bool)),
                    "u8" | "i8" => Some(parse_quote!(::core::primitive::#name)),
                    "u16" | "i16" | "u32" | "i32" | "u64" | "i64" | "u128" | "i128" | "f32" | "f64" => {
                        let wire = format_ident!("{}", name.to_string().to_uppercase());
                        Some(parse_quote!(::flatty::wire::le::#wire))
                    }
                    "usize" | "isize" => return Err(Error::new_spanned(ty, "use a fixed-width integer for a wire field")),
                    _ => None,
                };
                if let Some(repr) = repr {
                    // Make rustc check the primitive on the way back. A local
                    // alias named u16 could otherwise silently change byte order.
                    *ty = parse_quote!(::core::primitive::#name);
                    return Ok(repr);
                }
            }
        }
        _ => {}
    }
    generics.make_where_clause().predicates.push(parse_quote! {
        #ty: ::flatty_repr::WireRepr<Repr: ::core::marker::Copy>
    });
    Ok(parse_quote!(<#ty as ::flatty_repr::WireRepr>::Repr))
}

fn convert(value: TokenStream, target: &Type) -> TokenStream {
    match target {
        Type::Array(array) => {
            let element = convert(quote!(__element), &array.elem);
            quote! { (#value).map(|__element| #element) }
        }
        Type::Group(g) => convert(value, &g.elem),
        Type::Paren(p) => convert(value, &p.elem),
        _ => quote!(::core::convert::Into::<#target>::into(#value)),
    }
}

/// Convert the fields of a struct or one variant. Keep user paths in the
/// declaring scope and leave the layout of the native type completely alone.
fn fields(
    fields: &mut Fields,
    generics: &mut Generics,
    borrowed: bool,
) -> syn::Result<(TokenStream, TokenStream, TokenStream)> {
    let mut bindings = TokenStream::new();
    let mut encode = TokenStream::new();
    let mut decode = TokenStream::new();
    for (i, field) in fields.iter_mut().enumerate() {
        check_attrs(&field.attrs)?;
        let key = member(field, i);
        let local = format_ident!("__field_{i}");
        let wire_ty = representation(&mut field.ty, generics)?;
        let to_wire = convert(quote!(#local), &wire_ty);
        let value = if borrowed { quote!(*#local) } else { quote!(#local) };
        let from_wire = convert(value, &field.ty);
        bindings.extend(quote!(#key: #local,));
        encode.extend(quote!(#key: #to_wire,));
        decode.extend(quote!(#key: #from_wire,));
        field.attrs.clear();
        field.ty = wire_ty;
    }
    Ok((bindings, encode, decode))
}

pub fn generate(mut input: DeriveInput) -> syn::Result<TokenStream> {
    let wire = companion_name(&input)?;
    generic::resolve_self(&mut input);
    let native = core::mem::replace(&mut input.ident, wire.clone());
    input.attrs.clear();
    let module = context::module_name(&wire);
    let generics = &mut input.generics;
    let (encode, decode) = match &mut input.data {
        Data::Struct(data) => {
            let (bindings, encode, decode) = fields(&mut data.fields, generics, false)?;
            (
                quote! { let #native { #bindings } = value; Self { #encode } },
                quote! { let #wire { #bindings } = value; Self { #decode } },
            )
        }
        Data::Enum(data) => {
            let fieldless = data.variants.iter().all(|v| v.fields.is_empty());
            let mut variants = Vec::new();
            let mut decode = TokenStream::new();
            for variant in &mut data.variants {
                check_attrs(&variant.attrs)?;
                if let Some((_, discriminant)) = &variant.discriminant {
                    return Err(Error::new_spanned(discriminant, "WireRepr requires implicit discriminants"));
                }
                variant.attrs.clear();
                let name = &variant.ident;
                let (bindings, into, from) = fields(&mut variant.fields, generics, true)?;
                variants.push((name.clone(), bindings.clone(), into));
                decode.extend(quote! {
                    #module::Ref::#name { #bindings } => Self::#name { #from },
                });
            }
            let direct = matching_fields(data).is_some();
            let arms = variants.into_iter().map(|(name, bindings, into)| {
                let build = if direct {
                    quote! { Self::#name { #into } }
                } else {
                    quote! {
                        <Self as ::flatty::FlatLayout>::from_init(#module::init::#name { #into })
                            .expect("sized fields fit in their variant")
                    }
                };
                quote! { #native::#name { #bindings } => #build, }
            });
            let view = if fieldless {
                quote!(value)
            } else {
                quote!(::flatty::FlatEnum::view(&value))
            };
            (quote!(match value { #(#arms)* }), quote!(match #view { #decode }))
        }
        Data::Union(_) => return Err(Error::new_spanned(&native, "WireRepr does not support unions")),
    };
    let (params, args, bounds) = input.generics.split_for_impl();
    Ok(quote! {
        #[doc = concat!("Fixed-width wire representation of `", stringify!(#native), "`.")]
        #[::flatty::flat(wire = true)]
        #input

        // Only the wire fields have to be Copy. Deriving these impls would
        // also require Copy on unrelated native type parameters.
        impl #params ::core::marker::Copy for #wire #args #bounds {}
        impl #params ::core::clone::Clone for #wire #args #bounds {
            fn clone(&self) -> Self { *self }
        }
        impl #params ::flatty_repr::WireRepr for #native #args #bounds {
            type Repr = #wire #args;
        }
        impl #params ::core::convert::From<#native #args> for #wire #args #bounds {
            fn from(value: #native #args) -> Self { #encode }
        }
        impl #params ::core::convert::From<#wire #args> for #native #args #bounds {
            fn from(value: #wire #args) -> Self { #decode }
        }
    })
}
