use crate::{utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Index};

pub fn validate_code(ctx: &Context, input: &DeriveInput, bytes_ident: &TokenStream) -> TokenStream {
    if let Data::Enum(data) = &input.data {
        let tag_type = ctx.info.tag_type.as_ref().unwrap();
        let var_count = Index::from(data.variants.len());
        quote! {
            let tag = unsafe {
                <::core::primitive::#tag_type as ::flatty::traits::FlatUnsized>::from_uninit_bytes_unchecked(#bytes_ident)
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

pub fn struct_(ctx: &Context, input: &DeriveInput, local: bool) -> TokenStream {
    if let Data::Enum(data) = &input.data {
        let tag_type = ctx.info.tag_type.as_ref().unwrap();
        let vis = if !local { Some(&input.vis) } else { None };
        let tag = ctx.idents.tag.as_ref().unwrap();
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
    if let Data::Enum(..) = &input.data {
        let self_ident = &input.ident;

        let generic_params = generic::without_defaults(&input.generics).params;
        let generic_args = generic::args(&input.generics);
        let where_clause = &input.generics.where_clause;

        let tag_type = ctx.idents.tag.as_ref().unwrap();

        assert!(!ctx.info.sized);
        quote! {
            impl<#generic_params> #self_ident<#generic_args>
            #where_clause
            {
                pub fn tag(&self) -> #tag_type {
                    self.storage.tag()
                }
            }
        }
    } else {
        panic!("Only enum has tag");
    }
}
