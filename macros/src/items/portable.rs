use crate::{utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput};

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let self_ident = &input.ident;

    let generic_params = generic::without_defaults(&input.generics).params;
    let generic_args = generic::args(&input.generics);
    let where_clause = generic::where_clause(input, quote! { ::flatty::Portable }, None);

    // Portable fields have alignment one, so repr(C) structs have no gaps,
    // including generic structs. Native enums can still have unused storage.
    // Force these checks even if no method on the enum is ever called.
    let checks = match &input.data {
        Data::Enum(data) if ctx.info.sized && !ctx.c_like_enum.unwrap() => {
            let assertions = data.variants.iter().map(|variant| {
                let types = variant.fields.iter().map(|field| &field.ty);
                quote! {
                    ::core::assert!(
                        ::core::mem::size_of::<Self>() == 1 #(+ ::core::mem::size_of::<#types>())*,
                        "every variant of a portable enum must initialize the entire representation",
                    );
                }
            });
            quote! {
                impl #self_ident {
                    const __FLATTY_CHECK_VARIANTS: () = { #(#assertions)* };
                }
                const _: () = #self_ident::__FLATTY_CHECK_VARIANTS;
            }
        }
        _ => quote! {},
    };

    quote! {
        #checks
        unsafe impl<#generic_params> ::flatty::Portable for #self_ident<#generic_args>
        #where_clause
        {
        }
    }
}
