use crate::{items::base, utils::generic, Context};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Field, Fields, Ident};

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

fn gen_ref_impl(ctx: &Context, input: &DeriveInput, mutable: bool, ref_ident: &Ident, method: Ident) -> TokenStream {
    let self_ident = &input.ident;
    let storage = format_ident!("__flatty_storage_{}", self_ident);
    let mut_ = mutable.then(|| quote! { mut });
    let tag = ctx.idents.tag.as_ref().unwrap();
    let (params, args, where_clause) = input.generics.split_for_impl();
    let mut ref_generics = input.generics.clone();
    ref_generics.params.insert(0, syn::parse_quote!('_));
    let (_, ref_args, _) = ref_generics.split_for_impl();
    let Data::Enum(data) = &input.data else { unreachable!() };
    let variants = data.variants.iter().enumerate().map(|(index, variant)| {
        let name = &variant.ident;
        let layout = base::layout_ident(index);
        let parts: Vec<_> = (0..variant.fields.len()).map(|i| format_ident!("__flatty_part_{i}")).collect();
        let prepare = if variant.fields.is_empty() {
            quote! {}
        } else if mutable {
            quote! {
                let data = unsafe { #storage::Storage::data_mut(&mut self.storage) };
                let [#(#parts),*] = ::flatty::utils::layout::Fields::split_mut(&Self::#layout, data);
            }
        } else {
            quote! { let data = #storage::Storage::data(&self.storage); }
        };
        let fields = variant.fields.iter().enumerate().map(|(i, field)| {
            let ty = &field.ty;
            let label = field.ident.as_ref().map(|name| quote! { #name: });
            let value = if mutable {
                let part = &parts[i];
                quote! { <#ty as ::flatty::traits::FlatLayout>::from_mut_uninit_bytes_unchecked(#part) }
            } else {
                quote! { <#ty as ::flatty::traits::FlatLayout>::from_uninit_bytes_unchecked(&data[Self::#layout.offsets[#i]..]) }
            };
            quote! { #label unsafe { #value } }
        });
        let result = match &variant.fields {
            Fields::Unit => quote! {},
            Fields::Named(_) => quote! { { #(#fields),* } },
            Fields::Unnamed(_) => quote! { ( #(#fields),* ) },
        };
        quote! {
            #tag::#name => {
                #prepare
                #ref_ident::#name #result
            }
        }
    });
    quote! {
        impl #params #self_ident #args #where_clause {
            pub fn #method(& #mut_ self) -> #ref_ident #ref_args {
                match #storage::Storage::tag(&self.storage) { #(#variants),* }
            }
        }
    }
}

pub fn ref_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, false, ctx.idents.ref_.as_ref().unwrap())
}

pub fn ref_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(ctx, input, false, ctx.idents.ref_.as_ref().unwrap(), format_ident!("as_ref"))
}

pub fn mut_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, true, ctx.idents.mut_.as_ref().unwrap())
}

pub fn mut_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(ctx, input, true, ctx.idents.mut_.as_ref().unwrap(), format_ident!("as_mut"))
}
