use crate::{context, items::base::member, utils::generic};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{parse_quote, Attribute, Data, DeriveInput, Error, Fields, Generics, LitStr};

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
        let ty = &field.ty;
        generics.make_where_clause().predicates.push(parse_quote! {
            #ty: ::flatty_repr::WireRepr<Repr: ::core::marker::Copy>
        });
        let value = if borrowed { quote!(*#local) } else { quote!(#local) };
        bindings.extend(quote!(#key: #local,));
        encode.extend(quote!(#key: <#ty as ::flatty_repr::WireRepr>::into_wire(#local),));
        decode.extend(quote!(#key: <#ty as ::flatty_repr::WireRepr>::from_wire(#value),));
        field.attrs.clear();
        field.ty = parse_quote!(<#ty as ::flatty_repr::WireRepr>::Repr);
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
            let mut encode = TokenStream::new();
            let mut decode = TokenStream::new();
            for variant in &mut data.variants {
                check_attrs(&variant.attrs)?;
                if let Some((_, discriminant)) = &variant.discriminant {
                    return Err(Error::new_spanned(discriminant, "WireRepr requires implicit discriminants"));
                }
                // Both native and stored layouts use initializers, so rustc
                // sees no direct construction of the generated variants.
                variant.attrs = vec![parse_quote!(#[allow(dead_code)])];
                let name = &variant.ident;
                let (bindings, into, from) = fields(&mut variant.fields, generics, true)?;
                encode.extend(quote! {
                    #native::#name { #bindings } =>
                        <Self as ::flatty::FlatLayout>::from_init(#module::init::#name { #into })
                            .expect("sized fields fit in their variant"),
                });
                decode.extend(quote! {
                    #module::Ref::#name { #bindings } => Self::#name { #from },
                });
            }
            (
                quote!(match value { #encode }),
                quote!(match ::flatty::FlatEnum::view(&value) { #decode }),
            )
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

            fn into_wire(self) -> #wire #args {
                ::core::convert::From::from(self)
            }

            fn from_wire(value: #wire #args) -> Self {
                ::core::convert::From::from(value)
            }
        }
        impl #params ::core::convert::From<#native #args> for #wire #args #bounds {
            fn from(value: #native #args) -> Self { #encode }
        }
        impl #params ::core::convert::From<#wire #args> for #native #args #bounds {
            fn from(value: #wire #args) -> Self { #decode }
        }
    })
}
