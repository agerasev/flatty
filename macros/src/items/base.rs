use crate::{items::unsized_, utils::generic, Context};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, Index, Member};

pub fn layout_ident(index: usize) -> Ident {
    format_ident!("__FLATTY_LAYOUT_{}", index)
}

pub fn member(field: &syn::Field, index: usize) -> Member {
    field
        .ident
        .clone()
        .map(Member::Named)
        .unwrap_or_else(|| Member::Unnamed(Index::from(index)))
}

fn fields_layout(ctx: &Context, fields: &Fields, index: usize) -> TokenStream {
    let name = layout_ident(index);
    let count = fields.len();
    let layouts = fields.iter().enumerate().map(|(i, field)| {
        let ty = &field.ty;
        if !ctx.info.sized && i + 1 == count {
            quote! { ::flatty::utils::layout::tail::<#ty>() }
        } else {
            quote! { ::core::alloc::Layout::new::<#ty>() }
        }
    });
    quote! {
        const #name: ::flatty::utils::layout::Fields<#count> =
            ::flatty::utils::layout::Fields::new([#(#layouts),*]);
    }
}

/// Generate one layout per payload. Sized structs use the compiler's
/// `offset_of!` directly and fieldless enums only need a tag validator.
pub fn self_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let ident = &input.ident;
    let (params, args, where_clause) = input.generics.split_for_impl();
    let items = match &input.data {
        Data::Struct(data) if !ctx.info.sized => {
            let layout = fields_layout(ctx, &data.fields, 0);
            let name = layout_ident(0);
            let last = data.fields.len() - 1;
            quote! {
                #layout
                const LAST_FIELD_OFFSET: usize = Self::#name.offsets[#last];
            }
        }
        Data::Enum(data) if !ctx.c_like_enum.unwrap() => {
            let tag = ctx.info.tag_type.as_ref().unwrap();
            let layouts = data
                .variants
                .iter()
                .enumerate()
                .map(|(i, variant)| fields_layout(ctx, &variant.fields, i));
            let align = if ctx.info.sized {
                quote! { ::core::mem::align_of::<Self>() }
            } else {
                quote! { <Self as ::flatty::traits::FlatLayout>::ALIGN }
            };
            quote! {
                const DATA_OFFSET: usize = ::core::mem::size_of::<::core::primitive::#tag>().next_multiple_of(#align);
                #(#layouts)*
            }
        }
        _ => return quote! {},
    };
    quote! {
        impl #params #ident #args #where_clause {
            #items
        }
    }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let ident = &input.ident;
    let (params, args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::traits::FlatLayout + ::core::marker::Sized },
        Some(quote! { ::flatty::traits::FlatLayout }),
    );
    let (min_size, size) = match &input.data {
        Data::Struct(data) => {
            let layout = layout_ident(0);
            let last = data.fields.iter().next_back().unwrap();
            let field = member(last, data.fields.len() - 1);
            (
                quote! { Self::#layout.min_size },
                quote! { Self::LAST_FIELD_OFFSET + ::flatty::traits::FlatLayout::size(&self.#field) },
            )
        }
        Data::Enum(data) => {
            let tag = ctx.idents.tag.as_ref().unwrap();
            let storage = format_ident!("__flatty_storage_{}", ident);
            let min = (0..data.variants.len())
                .map(layout_ident)
                .map(|layout| quote! { Self::#layout.min_size })
                .reduce(|a, b| quote! { ::flatty::utils::min(#a, #b) })
                .unwrap();
            let variants = data.variants.iter().enumerate().map(|(i, variant)| {
                let name = &variant.ident;
                let layout = layout_ident(i);
                let Some(last) = variant.fields.iter().next_back() else {
                    return quote! { #tag::#name => 0 };
                };
                let idx = variant.fields.len() - 1;
                let ty = &last.ty;
                // All fields before the last are sized. Only the occupied
                // size of the active tail can depend on the stored value.
                quote! {
                    #tag::#name => {
                        let offset = Self::#layout.offsets[#idx];
                        let data = #storage::Storage::data(&self.storage);
                        let tail = unsafe {
                            <#ty as ::flatty::traits::FlatLayout>::from_uninit_bytes_unchecked(&data[offset..])
                        };
                        offset + <#ty as ::flatty::traits::FlatLayout>::size(tail)
                    }
                }
            });
            (
                quote! { Self::DATA_OFFSET + #min },
                quote! { Self::DATA_OFFSET + match #storage::Storage::tag(&self.storage) { #(#variants),* } },
            )
        }
        Data::Union(_) => unreachable!(),
    };
    let pointers = unsized_::impl_(ctx, input);
    quote! {
        unsafe impl #params ::flatty::traits::FlatLayout for #ident #args #where_clause {
            #pointers
            const MIN_SIZE: usize = (#min_size).next_multiple_of(<Self as ::flatty::traits::FlatLayout>::ALIGN);

            fn size(&self) -> usize {
                (#size).next_multiple_of(<Self as ::flatty::traits::FlatLayout>::ALIGN)
            }
        }
    }
}
