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
        let vis = crate::context::in_child(&input.vis);
        let variants = data.variants.iter().fold(quote! {}, |accum, var| {
            let ident = &var.ident;
            quote! {
                #accum
                #ident,
            }
        });
        let bytes_ident = quote! {__flatty_bytes};
        let code = validate_code(ctx, input, &bytes_ident);
        // All supported tag representations are padding-free integers.
        // Only a u8 tag has a target-independent byte order and alignment.
        let byte_tag = (tag_type == "u8").then(|| {
            quote! {
                unsafe impl ::flatty::Unaligned for Tag {}
                unsafe impl ::flatty::Portable for Tag {}
            }
        });
        quote! {
            #[allow(dead_code)]
            #[derive(Clone, Copy, PartialEq, Eq, Debug)]
            #[repr(#tag_type)]
            #vis enum Tag {
                #variants
            }

            unsafe impl ::flatty::traits::FlatValidate for Tag {
                unsafe fn validate_unchecked(
                    #bytes_ident: &[::core::mem::MaybeUninit<::core::primitive::u8>],
                ) -> ::core::result::Result<(), ::flatty::Error> {
                    #code
                }
            }

            unsafe impl ::flatty::Flat for Tag {}
            unsafe impl ::flatty::AsBytes for Tag {}
            #byte_tag
        }
    } else {
        panic!("Only enum has tag");
    }
}
