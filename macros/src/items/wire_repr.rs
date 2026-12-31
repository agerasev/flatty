use crate::items::{base::member, enum_::is_c_like};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{parse_quote, Data, DeriveInput};

/// Keep an ordinary native enum alongside a generated wire type. Convert
/// field by field because a move of the native enum can discard unused bytes.
pub fn generate(input: &DeriveInput, wire: &Ident) -> TokenStream {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let native = &input.ident;
    let mut companion = input.clone();
    companion.ident = wire.clone();
    companion.attrs.clear();
    let Data::Enum(companion_data) = &mut companion.data else {
        unreachable!()
    };
    for variant in &mut companion_data.variants {
        variant.attrs.clear();
        for field in &mut variant.fields {
            field.attrs.clear();
            let ty = &field.ty;
            companion.generics.make_where_clause().predicates.push(parse_quote! {
                #ty: ::flatty::Wire + ::core::marker::Copy
            });
        }
    }

    let mut encode = TokenStream::new();
    let mut decode = TokenStream::new();
    let module = crate::context::module_name(wire);
    let fieldless = is_c_like(input);
    for variant in &data.variants {
        let name = &variant.ident;
        if fieldless {
            encode.extend(quote! { #native::#name {} => Self::#name {}, });
            decode.extend(quote! { #wire::#name {} => Self::#name {}, });
            continue;
        }
        let init = quote!(#module::init::#name);
        let fields = variant
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| member(f, i))
            .collect::<Vec<_>>();
        let values = (0..fields.len()).map(|i| format_ident!("__field_{i}")).collect::<Vec<_>>();
        encode.extend(quote! {
            #native::#name { #(#fields: #values,)* } =>
                <Self as ::flatty::FlatLayout>::from_init(#init { #(#fields: #values,)* }).expect("sized fields fit in their variant"),
        });
        decode.extend(quote! {
            #module::Ref::#name { #(#fields: #values,)* } => Self::#name { #(#fields: *#values,)* },
        });
    }
    let value = if fieldless {
        quote!(value)
    } else {
        quote!(::flatty::FlatEnum::view(&value))
    };
    let (params, args, bounds) = companion.generics.split_for_impl();
    quote! {
        #[doc = concat!("Fixed-width wire representation of [`", stringify!(#native), "`].")]
        #[::flatty::flat(wire = true)]
        #[derive(Clone, Copy)]
        #companion

        impl #params ::core::convert::From<#native #args> for #wire #args #bounds {
            fn from(value: #native #args) -> Self {
                match value { #encode }
            }
        }
        impl #params ::core::convert::From<#wire #args> for #native #args #bounds {
            fn from(value: #wire #args) -> Self {
                match #value { #decode }
            }
        }
    }
}
