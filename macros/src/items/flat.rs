use crate::{utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::DeriveInput;

pub fn impl_(_ctx: &Context, input: &DeriveInput) -> TokenStream {
    let self_ident = &input.ident;

    let (generic_params, generic_args, bounds) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::Flat + ::core::marker::Sized },
        Some(quote! { ::flatty::Flat }),
    );

    // A destructor would invalidate the no-drop contract of Flat. An explicit
    // Drop impl makes these two impls overlap, even on a generic or unsized type.
    quote! {
        const _: () = {
            #[allow(dead_code)]
            trait FlatTypesMustNotImplementDrop {}
            #[allow(drop_bounds)]
            impl<T: ::core::ops::Drop + ?::core::marker::Sized> FlatTypesMustNotImplementDrop for T {}
            impl #generic_params FlatTypesMustNotImplementDrop for #self_ident #generic_args #bounds {}
        };

        unsafe impl #generic_params ::flatty::Flat for #self_ident #generic_args
        #where_clause
        {
        }
    }
}
