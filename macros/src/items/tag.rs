use crate::Context;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Index};

pub fn validate_code(ctx: &Context, input: &DeriveInput, bytes_ident: &TokenStream) -> TokenStream {
    if let Data::Enum(data) = &input.data {
        let tag_type = ctx.info.tag_type.as_ref().unwrap();
        let var_count = Index::from(data.variants.len());
        quote! {
            let tag = unsafe {
                <::core::primitive::#tag_type as ::flatty::traits::FlatLayout>::from_uninit_bytes_unchecked(#bytes_ident)
            };
            if (*tag as ::core::primitive::u64) < #var_count {
                ::core::result::Result::Ok(())
            } else {
                ::core::result::Result::Err(::flatty::error::Error {
                    kind: ::flatty::error::ErrorKind::InvalidEnumTag,
                    pos: 0,
                })
            }
        }
    } else {
        panic!("Only enum has tag");
    }
}

pub fn struct_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    if let Data::Enum(data) = &input.data {
        let tag_type = ctx.info.tag_type.as_ref().unwrap();
        let vis = &input.vis;
        let tag = &ctx.idents.tag;
        let variants = data.variants.iter().fold(quote! {}, |accum, var| {
            let ident = &var.ident;
            quote! {
                #accum
                #ident,
            }
        });
        let bytes_ident = quote! {__flatty_bytes};
        let code = validate_code(ctx, input, &bytes_ident);
        quote! {
            #[allow(dead_code)]
            #[derive(Clone, Copy, PartialEq, Eq, Debug)]
            #[repr(#tag_type)]
            #vis enum #tag {
                #variants
            }

            unsafe impl ::flatty::traits::FlatValidate for #tag {
                unsafe fn validate_unchecked(
                    #bytes_ident: &[::core::mem::MaybeUninit<::core::primitive::u8>],
                ) -> ::core::result::Result<(), ::flatty::Error> {
                    #code
                }
            }

            unsafe impl ::flatty::Flat for #tag {}
        }
    } else {
        panic!("Only enum has tag");
    }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let ident = &input.ident;
    let (params, args, bounds) = input.generics.split_for_impl();
    let tag = &ctx.idents.tag;
    let body = if ctx.stored() {
        quote! { self.storage.tag() }
    } else {
        let variants = data.variants.iter().map(|v| &v.ident);
        quote! { match self { #(Self::#variants { .. } => #tag::#variants,)* } }
    };
    quote! {
        impl #params #ident #args #bounds {
            pub fn tag(&self) -> #tag { #body }
        }
    }
}
