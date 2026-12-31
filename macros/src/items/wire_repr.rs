use crate::items::base::member;
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{Data, DeriveInput};

/// Keep the tag, field order and fixed width of the original enum. Moving the
/// native enum can discard unused payload bytes, so convert field by field.
pub fn generate(input: &DeriveInput, wire: &Ident) -> TokenStream {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let vis = &input.vis;
    let native = &input.ident;
    let mut variants = TokenStream::new();
    let mut encode = TokenStream::new();
    let mut decode = TokenStream::new();
    for variant in &data.variants {
        let name = &variant.ident;
        let types = variant.fields.iter().map(|field| &field.ty);
        let sizes = types.clone();
        let reserved = quote! { ::core::mem::size_of::<#native>() - 1 #(- ::core::mem::size_of::<#sizes>())* };
        let fields = variant
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| member(f, i))
            .collect::<Vec<_>>();
        let values = (0..fields.len()).map(|i| format_ident!("__field_{i}")).collect::<Vec<_>>();
        variants.extend(quote! { #name(#(#types,)* [::core::primitive::u8; #reserved]), });
        encode.extend(quote! {
            #native::#name { #(#fields: #values,)* } => #wire::#name(#(#values,)* [0; #reserved]),
        });
        decode.extend(quote! {
            #wire::#name(#(#values,)* _) => #native::#name { #(#fields: #values,)* },
        });
    }
    quote! {
        #[doc = concat!("Fixed-width wire representation of [`", stringify!(#native), "`].")]
        #[::flatty::flat(wire = true)]
        #[derive(Clone, Copy)]
        #vis enum #wire { #variants }

        impl ::core::convert::From<#native> for #wire {
            fn from(value: #native) -> Self {
                match value { #encode }
            }
        }
        impl ::core::convert::From<#wire> for #native {
            fn from(value: #wire) -> Self {
                match value { #decode }
            }
        }
    }
}
