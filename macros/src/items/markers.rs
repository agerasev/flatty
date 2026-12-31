use crate::{utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields};

fn marker_impl(input: &DeriveInput, marker: TokenStream, extra_bounds: TokenStream) -> TokenStream {
    let self_ident = &input.ident;
    let (generic_params, generic_args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(input, quote! { #marker #extra_bounds }, None);

    quote! {
        unsafe impl #generic_params #marker for #self_ident #generic_args
        #where_clause
        {}
    }
}

fn check_size(fields: &Fields, tag_size: TokenStream) -> TokenStream {
    let types = fields.iter().map(|field| &field.ty);
    quote! {
        ::core::assert!(
            ::core::mem::size_of::<Self>() == #tag_size #(+ ::core::mem::size_of::<#types>())*,
            "AsBytes requires a layout with no padding or unused variant bytes",
        );
    }
}

fn as_bytes_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    if ctx.info.sized && ctx.stored() {
        // The private storage covers the full payload, including any spare
        // bytes. Every field is byte-aligned and preserves initialization.
        return marker_impl(input, quote! { ::flatty::AsBytes }, quote! {});
    }
    let self_ident = &input.ident;
    let mut extra_bounds = quote! {};
    let mut checks = quote! {};

    if ctx.info.sized && input.generics.params.is_empty() {
        // Check the actual target layout. Comparing each variant separately
        // catches both alignment padding and unused payload storage.
        let assertions = match &input.data {
            Data::Struct(data) => check_size(&data.fields, quote! { 0 }),
            Data::Enum(data) => {
                let tag = ctx.info.tag_type.as_ref().unwrap();
                let variants = data
                    .variants
                    .iter()
                    .map(|variant| check_size(&variant.fields, quote! { ::core::mem::size_of::<::core::primitive::#tag>() }));
                quote! { #(#variants)* }
            }
            Data::Union(_) => unreachable!(),
        };
        // Force evaluation even if no method on this type is ever called.
        checks = quote! {
            impl #self_ident {
                const __FLATTY_CHECK_LAYOUT: () = { #assertions };
            }
            const _: () = #self_ident::__FLATTY_CHECK_LAYOUT;
        };
    } else if let Data::Struct(data) = &input.data {
        // A repr(C) wrapper has its single field's layout. With multiple
        // fields, byte alignment rules out both internal and trailing gaps.
        if data.fields.len() > 1 {
            extra_bounds = quote! { + ::flatty::Unaligned };
        }
    }
    // For generic native wire enums we also need the alignment proof at
    // the impl boundary. The or-pattern in enum_ checks field identity.
    if ctx.info.sized && ctx.info.wire && matches!(input.data, Data::Enum(_)) {
        extra_bounds = quote! { + ::flatty::Unaligned };
    }
    let impl_ = marker_impl(input, quote! { ::flatty::AsBytes }, extra_bounds);
    quote! { #checks #impl_ }
}

pub fn impls(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let mut impls = TokenStream::new();
    if ctx.info.as_bytes {
        impls.extend(as_bytes_impl(ctx, input));
    }
    if ctx.info.unaligned {
        impls.extend(marker_impl(input, quote! { ::flatty::Unaligned }, quote! {}));
    }
    if ctx.info.portable {
        impls.extend(marker_impl(input, quote! { ::flatty::Portable }, quote! {}));
    }
    impls
}
