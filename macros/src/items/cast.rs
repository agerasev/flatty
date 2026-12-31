use crate::{
    items::tag,
    utils::{generic, type_list, FieldIter},
    Context,
};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput};

fn validate_method(ctx: &Context, input: &DeriveInput) -> TokenStream {
    fn collect_fields<I: FieldIter>(fields: &I, bytes: TokenStream) -> TokenStream {
        let iter = fields.iter();
        if iter.len() == 0 {
            return quote! { ::core::result::Result::Ok(()) };
        }
        let type_list = type_list(iter);
        quote! {
            unsafe {
                let fields = ::flatty::utils::iter::BytesIter::new_unchecked(
                    #bytes,
                    ::flatty::utils::iter::type_list!(#type_list),
                );
                ::flatty::utils::iter::ValidateIter::validate_all(fields)
            }
        }
    }

    let body = match &input.data {
        Data::Struct(struct_data) => collect_fields(&struct_data.fields, quote! { __flatty_bytes }),
        Data::Enum(enum_data) => {
            if !ctx.c_like_enum.unwrap() {
                let tag_type = ctx.idents.tag.as_ref().unwrap();
                let validate_tag = quote! {
                    <#tag_type as ::flatty::traits::FlatValidate>::validate_unchecked(__flatty_bytes)?;
                    <#tag_type as ::flatty::traits::FlatUnsized>::from_uninit_bytes_unchecked(__flatty_bytes)
                };
                let variants = enum_data.variants.iter().fold(quote! {}, |accum, variant| {
                    let items = collect_fields(&variant.fields, quote! { data });
                    let var_name = &variant.ident;
                    quote! {
                        #accum
                        #tag_type::#var_name => { #items }
                    }
                });
                let size_check = if !ctx.info.sized {
                    quote! {
                        if data.len() < Self::DATA_MIN_SIZES[*tag as usize] {
                            return ::core::result::Result::Err(::flatty::error::Error {
                                kind: ::flatty::error::ErrorKind::InsufficientSize,
                                pos: Self::DATA_OFFSET,
                            });
                        }
                    }
                } else {
                    quote! {}
                };

                quote! {
                    let tag = unsafe { #validate_tag };
                    let data = &__flatty_bytes[Self::DATA_OFFSET..];

                    #size_check

                    match tag {
                        #variants
                    }.map_err(|e| e.offset(Self::DATA_OFFSET))
                }
            } else {
                tag::validate_code(ctx, input, &quote! {__flatty_bytes})
            }
        }
        Data::Union(_union_data) => unimplemented!(),
    };
    let limit = if ctx.info.sized {
        quote! {}
    } else {
        quote! {
            let len = ::flatty::utils::floor_mul(__flatty_bytes.len(), <Self as ::flatty::traits::FlatBase>::ALIGN);
            let __flatty_bytes = &__flatty_bytes[..len];
        }
    };
    quote! {
        unsafe fn validate_unchecked(
            __flatty_bytes: &[::core::mem::MaybeUninit<::core::primitive::u8>],
        ) -> ::core::result::Result<(), ::flatty::Error> {
            #limit
            #body
        }
    }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let self_ident = &input.ident;

    let generic_params = generic::without_defaults(&input.generics).params;
    let generic_args = generic::args(&input.generics);
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::Flat + ::core::marker::Sized },
        if ctx.info.sized {
            None
        } else {
            Some(quote! { ::flatty::Flat })
        },
    );

    let validate_method = validate_method(ctx, input);

    quote! {
        unsafe impl<#generic_params> ::flatty::traits::FlatValidate for #self_ident<#generic_args>
        #where_clause
        {
            #validate_method
        }
    }
}
