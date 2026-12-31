use crate::{utils::generic, Context};
use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{DeriveInput, Ident};

pub fn struct_(ctx: &Context, input: &DeriveInput) -> (TokenStream, TokenStream) {
    let attrs = &input.attrs;
    let vis = &input.vis;
    let self_ident = &input.ident;

    let generic_params = &input.generics.params;
    let (_, _, where_clause) = input.generics.split_for_impl();

    let module = &ctx.module;
    let tag_type = quote!(#module::Tag);
    let align_as_type = quote!(<Self as ::flatty::FlatLayout>::AlignAs);

    let send_impl = gen_unsafe_trait(input, &Ident::new("Send", Span::call_site()));
    let sync_impl = gen_unsafe_trait(input, &Ident::new("Sync", Span::call_site()));

    let storage = quote! {
        // The declaring module can access even private fields of the outer
        // type. Keep the tag and raw bytes behind a separate privacy boundary.
        pub(super) mod storage {
            use ::core::{mem::MaybeUninit, primitive::u8};

            #[repr(C)]
            pub(in super::super) struct Storage<Tag, Align> {
                tag: Tag,
                _align: [Align; 0],
                data: [MaybeUninit<u8>],
            }

            impl<Tag: ::core::marker::Copy, Align> Storage<Tag, Align> {
                pub(in super::super) fn tag(&self) -> Tag {
                    self.tag
                }

                pub(in super::super) fn data(&self) -> &[MaybeUninit<u8>] {
                    &self.data
                }

                pub(in super::super) unsafe fn data_mut(&mut self) -> &mut [MaybeUninit<u8>] {
                    &mut self.data
                }
            }
        }
    };
    let definition = quote! {
        #(#attrs)*
        #[repr(transparent)]
        #vis struct #self_ident<#generic_params>
        #where_clause
        {
            storage: #module::storage::Storage<#tag_type, #align_as_type>,
        }

        #send_impl
        #sync_impl
    };
    (definition, storage)
}

fn gen_unsafe_trait(input: &DeriveInput, trait_: &Ident) -> TokenStream {
    let self_ident = &input.ident;

    let (params, args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(input, quote! { ::core::marker::#trait_ }, None);
    quote! {
        unsafe impl #params ::core::marker::#trait_ for #self_ident #args #where_clause {}
    }
}
