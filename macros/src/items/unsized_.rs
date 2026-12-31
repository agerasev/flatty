use crate::Context;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput};

/// Provide the alignment type and reconstruct the metadata of the unsized tail.
/// FlatLayout computes the reverse conversion from Rust's own layout.
pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let align_as_ident = ctx.idents.align_as.as_ref().unwrap();
    let (_, generic_args, _) = input.generics.split_for_impl();
    let body = match &input.data {
        Data::Struct(data) => {
            let last_ty = &data.fields.iter().next_back().unwrap().ty;
            quote! {
                // Both pointers have the tail field's metadata. Shift only the
                // address back to the start of the enclosing structure.
                let offset = Self::LAST_FIELD_OFFSET;
                let tail = unsafe { bytes.add(offset) }.cast_slice(len - offset);
                let field = unsafe { <#last_ty as ::flatty::traits::FlatLayout>::ptr_from_bytes(tail) };
                unsafe { field.byte_sub(offset) as *mut Self }
            }
        }
        Data::Enum(_) => quote! {
            bytes.cast_slice(len - Self::DATA_OFFSET) as *mut Self
        },
        Data::Union(_) => unreachable!(),
    };
    quote! {
        type AlignAs = #align_as_ident #generic_args;

        unsafe fn ptr_from_bytes(__flatty_bytes: *mut [::core::primitive::u8]) -> *mut Self {
            let len = ::flatty::utils::floor_mul(__flatty_bytes.len(), <Self as ::flatty::traits::FlatLayout>::ALIGN);
            let bytes = __flatty_bytes.cast::<::core::primitive::u8>();
            #body
        }
    }
}
