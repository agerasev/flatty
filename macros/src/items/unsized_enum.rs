use crate::{
    utils::{generic, type_list},
    Context,
};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{spanned::Spanned, Data, DeriveInput, Field, Fields, Ident, WhereClause};

pub fn struct_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let vis = &input.vis;
    let self_ident = &input.ident;

    let generic_params = &input.generics.params;
    let generic_args = generic::args(&input.generics);
    let where_clause = &input.generics.where_clause;

    let tag_type = ctx.idents.tag.as_ref().unwrap();
    let align_as_ident = ctx.idents.align_as.as_ref().unwrap();
    let align_as_type = quote! { #align_as_ident<#generic_args> };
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

    let generic_params = generic::without_defaults(&input.generics).params;
    let generic_args = generic::args(&input.generics);
    let where_clause = &input.generics.where_clause;

    let bounds = if let Data::Enum(data) = &input.data {
        data.variants
            .iter()
            .flat_map(|var| var.fields.iter())
            .fold(quote! {}, |accum, field| {
                let ty = &field.ty;
                quote! {
                    #accum
                    #ty: ::core::marker::#trait_,
                }
            })
    } else {
        unreachable!();
    };
    let where_clause = match where_clause {
        None => quote! { where #bounds },
        Some(WhereClause { predicates, .. }) => {
            let mut accum = quote! { where #predicates };
            if !predicates.empty_or_trailing() {
                accum = quote! { #accum, };
            }
            quote! { #accum #bounds }
        }
    };

    quote! {
        unsafe impl<#generic_params> ::core::marker::#trait_ for #self_ident<#generic_args>
        #where_clause
        {}
    }
}

fn gen_ref_struct(_ctx: &Context, input: &DeriveInput, mutable: bool, ref_ident: &Ident) -> TokenStream {
    let mut_ = if mutable { Some(quote! { mut }) } else { None };
    let map_field = |field: &Field| {
        let ty = &field.ty;
        let prefix = match &field.ident {
            Some(ident) => quote! { #ident: },
            None => quote! {},
        };
        quote! { #prefix &'__flatty_a #mut_ #ty }
    };

    let vis = &input.vis;

    let generic_params = &input.generics.params;
    let where_clause = &input.generics.where_clause;

    let variants = if let Data::Enum(data) = &input.data {
        data.variants.iter().fold(quote! {}, |accum, var| {
            let var_ident = &var.ident;
            let contents = var.fields.iter().fold(quote! {}, |a, f| {
                let item = map_field(f);
                quote! { #a #item, }
            });
            let fields = match &var.fields {
                Fields::Unit => quote! {},
                Fields::Named(..) => quote! { { #contents } },
                Fields::Unnamed(..) => quote! { (#contents) },
            };
            quote! {
                #accum
                #var_ident #fields,
            }
        })
    } else {
        unreachable!();
    };

    quote! {
        #[allow(dead_code)]
        #vis enum #ref_ident<'__flatty_a, #generic_params>
        #where_clause
        {
            #variants
        }
    }
}

fn gen_ref_impl(
    ctx: &Context,
    input: &DeriveInput,
    mutable: bool,
    ref_ident: &Ident,
    ref_method_name: TokenStream,
    iter_data_type: TokenStream,
) -> TokenStream {
    let self_ident = &input.ident;
    let storage = format_ident!("__flatty_storage_{}", self_ident);
    let mut_ = if mutable { Some(quote! { mut }) } else { None };
    let payload = if mutable {
        quote! { #storage::Storage::data_mut(&mut self.storage) }
    } else {
        quote! { #storage::Storage::data(&self.storage) }
    };
    let tag_type = ctx.idents.tag.as_ref().unwrap();

    let generic_params = generic::without_defaults(&input.generics).params;
    let generic_args = generic::args(&input.generics);
    let where_clause = &input.generics.where_clause;

    let match_body = if let Data::Enum(data) = &input.data {
        let bind = |i: usize, f: &Field| -> Ident {
            match &f.ident {
                Some(ident) => ident.clone(),
                None => Ident::new(&format!("b{i}"), f.span()),
            }
        };
        data.variants.iter().fold(quote! {}, |accum, var| {
            let var_ident = &var.ident;
            let bindings = if !var.fields.is_empty() {
                let preface = {
                    let type_list = type_list(var.fields.iter());
                    quote! {
                        let iter = unsafe {
                            ::flatty::utils::iter::DataIter::new_unchecked(
                                ::flatty::utils::iter::#iter_data_type::new(#payload),
                                ::flatty::utils::iter::type_list!(#type_list),
                            )
                        };
                    }
                };
                let bindings = {
                    let iter = var.fields.iter();
                    let len = iter.len();
                    iter.enumerate().fold(quote! {}, |a, (i, f)| {
                        let binding = bind(i, f);
                        let value = if i + 1 < len {
                            quote! { let (iter, #binding) = iter.next(); }
                        } else {
                            quote! { let #binding = iter.finalize(); }
                        };
                        quote! {
                            #a
                            #value
                        }
                    })
                };
                quote! {
                    #preface
                    #bindings
                }
            } else {
                quote! {}
            };
            let result = {
                let pattern = {
                    let contents = var.fields.iter().enumerate().fold(quote! {}, |a, (i, f)| {
                        let binding = bind(i, f);
                        quote! { #a #binding, }
                    });
                    match &var.fields {
                        Fields::Unit => quote! {},
                        Fields::Named(..) => quote! { { #contents } },
                        Fields::Unnamed(..) => quote! { (#contents) },
                    }
                };
                quote! { #ref_ident::#var_ident #pattern }
            };
            quote! {
                #accum
                #tag_type::#var_ident => {
                    #bindings
                    #result
                }
            }
        })
    } else {
        unreachable!();
    };

    quote! {
        impl<#generic_params> #self_ident<#generic_args>
        #where_clause
        {
            pub fn #ref_method_name(& #mut_ self) -> #ref_ident<'_, #generic_args> {
                match self.storage.tag() {
                    #match_body
                }
            }
        }
    }
}

pub fn ref_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, false, ctx.idents.ref_.as_ref().unwrap())
}

pub fn ref_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(
        ctx,
        input,
        false,
        ctx.idents.ref_.as_ref().unwrap(),
        quote! { as_ref },
        quote! { UncheckedRefData },
    )
}

pub fn mut_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, true, ctx.idents.mut_.as_ref().unwrap())
}

pub fn mut_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(
        ctx,
        input,
        true,
        ctx.idents.mut_.as_ref().unwrap(),
        quote! { as_mut },
        quote! { UncheckedMutData },
    )
}
