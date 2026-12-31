use crate::{
    items::{base, tag},
    utils::generic,
    Context,
};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields};

fn validate_fields(fields: &Fields, layout: Option<usize>) -> TokenStream {
    let checks = fields.iter().enumerate().map(|(i, field)| {
        let ty = &field.ty;
        let offset = if let Some(index) = layout {
            let name = base::layout_ident(index);
            quote! { Self::#name.offsets[#i] }
        } else {
            let member = base::member(field, i);
            quote! { ::core::mem::offset_of!(Self, #member) }
        };
        quote! {
            let offset = #offset;
            unsafe { <#ty as ::flatty::traits::FlatValidate>::validate_unchecked(&__flatty_bytes[offset..]) }
                .map_err(|error| error.offset(__flatty_offset + offset))?;
        }
    });
    quote! { #(#checks)* }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let ident = &input.ident;
    let (params, args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::Flat + ::core::marker::Sized },
        (!ctx.info.sized).then(|| quote! { ::flatty::Flat }),
    );
    let limit = (!ctx.info.sized).then(|| {
        quote! {
            let len = ::flatty::utils::floor_mul(__flatty_bytes.len(), <Self as ::flatty::traits::FlatLayout>::ALIGN);
            let __flatty_bytes = &__flatty_bytes[..len];
        }
    });
    let body = match &input.data {
        Data::Struct(data) => {
            let checks = validate_fields(&data.fields, (!ctx.info.sized).then_some(0));
            quote! {
                let __flatty_offset = 0;
                #checks
                ::core::result::Result::Ok(())
            }
        }
        Data::Enum(_) if ctx.fieldless() => tag::validate_code(ctx, input, &quote! { __flatty_bytes }),
        Data::Enum(data) => {
            let module = &ctx.module;
            let tag = quote!(#module::Tag);
            let variants = data.variants.iter().enumerate().map(|(i, variant)| {
                let name = &variant.ident;
                let layout = base::layout_ident(i);
                let size_check = (!ctx.info.sized).then(|| {
                    quote! {
                        ::flatty::utils::layout::Fields::check_len(&Self::#layout, __flatty_bytes.len(), __flatty_offset)?;
                    }
                });
                let checks = validate_fields(&variant.fields, Some(i));
                quote! {
                    #tag::#name => {
                        #size_check
                        #checks
                    }
                }
            });
            quote! {
                let tag = unsafe {
                    <#tag as ::flatty::traits::FlatValidate>::validate_unchecked(__flatty_bytes)?;
                    <#tag as ::flatty::traits::FlatLayout>::from_uninit_bytes_unchecked(__flatty_bytes)
                };
                let __flatty_offset = Self::DATA_OFFSET;
                let __flatty_bytes = &__flatty_bytes[__flatty_offset..];
                match tag { #(#variants),* }
                ::core::result::Result::Ok(())
            }
        }
        Data::Union(_) => unreachable!(),
    };
    quote! {
        unsafe impl #params ::flatty::traits::FlatValidate for #ident #args #where_clause {
            unsafe fn validate_unchecked(
                __flatty_bytes: &[::core::mem::MaybeUninit<::core::primitive::u8>],
            ) -> ::core::result::Result<(), ::flatty::Error> {
                #limit
                #body
            }
        }
    }
}
