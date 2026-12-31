use crate::{utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput};

fn ptr_from_bytes_method(_ctx: &Context, input: &DeriveInput) -> TokenStream {
    let body = match &input.data {
        Data::Struct(struct_data) => {
            assert!(!struct_data.fields.is_empty());
            let last_ty = &struct_data.fields.iter().next_back().unwrap().ty;
            quote! {
                use ::flatty::utils::mem::{offset_slice_ptr_start, cast_wide_ptr_with_offset, set_slice_ptr_len, slice_ptr_len};
                // Rust rounds the entire DST up to its alignment, even when
                // the trailing field itself has a smaller alignment.
                let len = ::flatty::utils::floor_mul(slice_ptr_len(__flatty_bytes), <Self as ::flatty::traits::FlatBase>::ALIGN);
                let __flatty_bytes = set_slice_ptr_len(__flatty_bytes, len);
                cast_wide_ptr_with_offset!(
                    Self,
                    <#last_ty as ::flatty::traits::FlatUnsized>::ptr_from_bytes(offset_slice_ptr_start(__flatty_bytes, Self::LAST_FIELD_OFFSET as isize)),
                    -(Self::LAST_FIELD_OFFSET as isize),
                )
            }
        }
        Data::Enum(..) => quote! {
            use ::flatty::utils::{floor_mul, mem::{set_slice_ptr_len, slice_ptr_len}};
            set_slice_ptr_len(__flatty_bytes, floor_mul(slice_ptr_len(__flatty_bytes) - Self::DATA_OFFSET, <Self as ::flatty::traits::FlatBase>::ALIGN)) as *mut Self
        },
        Data::Union(..) => unimplemented!(),
    };
    quote! {
        unsafe fn ptr_from_bytes(__flatty_bytes: *mut [::core::primitive::u8]) -> *mut Self {
            unsafe { #body }
        }
    }
}

fn ptr_to_bytes_method(_ctx: &Context, input: &DeriveInput) -> TokenStream {
    let body = match &input.data {
        Data::Struct(struct_data) => {
            assert!(!struct_data.fields.is_empty());
            let last_ty = &struct_data.fields.iter().next_back().unwrap().ty;
            quote! {
                use ::flatty::utils::mem::{offset_slice_ptr_start, cast_wide_ptr_with_offset, set_slice_ptr_len, slice_ptr_len};
                let bytes = offset_slice_ptr_start(
                    <#last_ty as ::flatty::traits::FlatUnsized>::ptr_to_bytes(cast_wide_ptr_with_offset!(#last_ty, this, Self::LAST_FIELD_OFFSET as isize)),
                    -(Self::LAST_FIELD_OFFSET as isize),
                );
                set_slice_ptr_len(bytes, ::flatty::utils::ceil_mul(slice_ptr_len(bytes), <Self as ::flatty::traits::FlatBase>::ALIGN))
            }
        }
        Data::Enum(..) => quote! {
            use ::flatty::utils::mem::{set_slice_ptr_len, slice_ptr_len};
            let __flatty_bytes = this as *mut [::core::primitive::u8];
            set_slice_ptr_len(__flatty_bytes, Self::DATA_OFFSET + slice_ptr_len(__flatty_bytes))
        },
        Data::Union(..) => unimplemented!(),
    };
    quote! {
        unsafe fn ptr_to_bytes(this: *mut Self) -> *mut [::core::primitive::u8] {
            unsafe { #body }
        }
    }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    assert!(!ctx.info.sized);

    let self_ident = &input.ident;

    let generic_params = generic::without_defaults(&input.generics).params;
    let generic_args = generic::args(&input.generics);
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::traits::FlatBase + ::core::marker::Sized },
        if ctx.info.sized {
            None
        } else {
            Some(quote! { ::flatty::traits::FlatUnsized })
        },
    );

    let align_as_ident = ctx.idents.align_as.as_ref().unwrap();
    let align_as_type = quote! { #align_as_ident<#generic_args> };
    let ptr_from_bytes_method = ptr_from_bytes_method(ctx, input);
    let ptr_to_bytes_method = ptr_to_bytes_method(ctx, input);

    quote! {
        unsafe impl<#generic_params> ::flatty::traits::FlatUnsized for #self_ident<#generic_args>
        #where_clause
        {
            type AlignAs = #align_as_type;

            #ptr_from_bytes_method
            #ptr_to_bytes_method
        }
    }
}
