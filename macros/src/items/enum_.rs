use crate::{items::base, Context};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DataEnum, DeriveInput, Field, Fields, Ident};

pub fn is_c_like(input: &DeriveInput) -> bool {
    if let Data::Enum(data) = &input.data {
        data.variants.iter().all(|var| var.fields.is_empty())
    } else {
        panic!("Enum is expected")
    }
}

/// Pair each field with one field of the first variant, ignoring names and
/// order. This only selects the representation. For generic inputs rustc
/// must also check that the matched bindings have the same types.
pub fn matching_fields(data: &DataEnum) -> Option<TokenStream> {
    let first = &data.variants.first()?.fields;
    let mut patterns = Vec::new();
    for variant in &data.variants {
        if variant.fields.len() != first.len() {
            return None;
        }
        let name = &variant.ident;
        let mut available: Vec<_> = first.iter().enumerate().collect();
        let mut bindings = Vec::new();
        for (i, field) in variant.fields.iter().enumerate() {
            let pos = available.iter().position(|(_, other)| field.ty == other.ty)?;
            let (index, _) = available.swap_remove(pos);
            let member = base::member(field, i);
            let binding = format_ident!("__flatty_field_{index}");
            bindings.push(quote! { #member: #binding });
        }
        patterns.push(quote! { Self::#name { #(#bindings,)* } });
    }
    Some(quote! { #(#patterns)|* })
}

fn gen_ref_struct(ctx: &Context, input: &DeriveInput, mutable: bool, ref_ident: &Ident) -> TokenStream {
    if ctx.fieldless() {
        // There are no fields to project. Borrow the original enum directly.
        let vis = &input.vis;
        let ident = &input.ident;
        let (params, args, _) = input.generics.split_for_impl();
        return quote! { #vis type #ref_ident #params = #ident #args; };
    }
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
    let tag = &ctx.idents.tag;
    let (params, args, where_clause) = input.generics.split_for_impl();
    if ctx.fieldless() {
        return quote! {
            impl #params #self_ident #args #where_clause {
                pub fn #method(& #mut_ self) -> & #mut_ #ref_ident #args { self }
            }
        };
    }
    let mut ref_generics = input.generics.clone();
    ref_generics.params.insert(0, syn::parse_quote!('_));
    let (_, ref_args, _) = ref_generics.split_for_impl();
    let Data::Enum(data) = &input.data else { unreachable!() };
    let variants = data.variants.iter().enumerate().map(|(index, variant)| {
        let name = &variant.ident;
        if !ctx.stored() {
            let members = variant.fields.iter().enumerate().map(|(i,f)| base::member(f,i));
            let fields = members.enumerate().map(|(i, member)| {
                let binding = format_ident!("__flatty_field_{i}");
                quote! { #member: #binding }
            }).collect::<Vec<_>>();
            return quote! {
                Self::#name { #(#fields,)* } => #ref_ident::#name { #(#fields,)* }
            };
        }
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
    let source = if ctx.stored() {
        quote! { #storage::Storage::tag(&self.storage) }
    } else {
        quote! { self }
    };
    quote! {
        impl #params #self_ident #args #where_clause {
            pub fn #method(& #mut_ self) -> #ref_ident #ref_args {
                match #source { #(#variants),* }
            }
        }
    }
}

pub fn ref_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, false, &ctx.idents.ref_)
}

pub fn ref_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(ctx, input, false, &ctx.idents.ref_, format_ident!("as_ref"))
}

pub fn mut_struct(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_struct(ctx, input, true, &ctx.idents.mut_)
}

pub fn mut_impl(ctx: &Context, input: &DeriveInput) -> TokenStream {
    gen_ref_impl(ctx, input, true, &ctx.idents.mut_, format_ident!("as_mut"))
}
