use crate::{utils::generic, Context};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{DeriveInput, Ident};

pub fn struct_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let vis = &input.vis;
    let self_ident = &input.ident;

    let generic_params = &input.generics.params;
    let (_, generic_args, where_clause) = input.generics.split_for_impl();

    let tag_type = ctx.idents.tag.as_ref().unwrap();
    let align_as_ident = ctx.idents.align_as.as_ref().unwrap();
    let align_as_type = quote! { #align_as_ident #generic_args };
    let storage = format_ident!("__flatty_storage_{}", self_ident);

    let send_impl = gen_unsafe_trait(input, &Ident::new("Send", Span::call_site()));
    let sync_impl = gen_unsafe_trait(input, &Ident::new("Sync", Span::call_site()));

    quote! {
        // The declaring module can access even private fields of the outer
        // type. Keep the tag and raw bytes behind a separate privacy boundary.
        #[allow(non_snake_case)]
        mod #storage {
            use ::core::{mem::MaybeUninit, primitive::u8};

            #[repr(C)]
            pub(super) struct Storage<Tag, Align> {
                tag: Tag,
                _align: [Align; 0],
                data: [MaybeUninit<u8>],
            }

            impl<Tag: ::core::marker::Copy, Align> Storage<Tag, Align> {
                pub(super) fn tag(&self) -> Tag {
                    self.tag
                }

                pub(super) fn data(&self) -> &[MaybeUninit<u8>] {
                    &self.data
                }

                pub(super) unsafe fn data_mut(&mut self) -> &mut [MaybeUninit<u8>] {
                    &mut self.data
                }
            }
        }

        #[repr(transparent)]
        #vis struct #self_ident<#generic_params>
        #where_clause
        {
            storage: #storage::Storage<#tag_type, #align_as_type>,
        }

        #send_impl
        #sync_impl
    }
}

fn gen_unsafe_trait(input: &DeriveInput, trait_: &Ident) -> TokenStream {
    let self_ident = &input.ident;

    let (params, args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(input, quote! { ::core::marker::#trait_ }, None);
    quote! {
        unsafe impl #params ::core::marker::#trait_ for #self_ident #args #where_clause {}
    }
}
