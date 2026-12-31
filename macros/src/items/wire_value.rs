use crate::{items::base, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{parse_quote, punctuated::Punctuated, Data, DeriveInput, Path, Token};

#[derive(Default)]
pub struct Derives(Vec<Path>);

impl Derives {
    pub fn view_attrs(&self) -> TokenStream {
        let paths = &self.0;
        if paths.is_empty() {
            return quote! {};
        }
        quote! { #[derive(#(#paths),*)] }
    }
}

pub fn prepare(ctx: &mut Context, input: &mut DeriveInput) -> syn::Result<Derives> {
    let Data::Enum(data) = &input.data else { unreachable!() };
    // These are layout requirements on the type itself, including its
    // constructors and field views, even in a generic instantiation.
    for field in data.variants.iter().flat_map(|v| &v.fields) {
        let ty = &field.ty;
        input.generics.make_where_clause().predicates.push(parse_quote! {
            #ty: ::flatty::Wire + ::core::marker::Sized
        });
    }

    // Equality, hashing and formatting describe the active fields. Reserved
    // bytes in a validated input may contain arbitrary initialized data.
    let mut views = Vec::new();
    for attr in core::mem::take(&mut input.attrs) {
        if !attr.path().is_ident("derive") {
            input.attrs.push(attr);
            continue;
        }
        let mut storage = Vec::new();
        for path in attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)? {
            match path.segments.last().unwrap().ident.to_string().as_str() {
                "Default" => ctx.info.default = true,
                "Debug" | "PartialEq" | "Eq" | "Hash" | "PartialOrd" | "Ord" => views.push(path),
                _ => storage.push(path),
            }
        }
        if !storage.is_empty() {
            input.attrs.push(parse_quote!(#[derive(#(#storage),*)]));
        }
    }
    Ok(Derives(views))
}

pub fn impls(ctx: &Context, input: &DeriveInput, derives: &Derives) -> TokenStream {
    let name = &input.ident;
    let Data::Enum(data) = &input.data else { unreachable!() };
    let (_, args, _) = input.generics.split_for_impl();
    let mut result = TokenStream::new();
    if let Some(index) = ctx.default_variant {
        let variant = &data.variants[index];
        let module = &ctx.module;
        let var = &variant.ident;
        let init = quote!(#module::init::#var);
        let mut generics = input.generics.clone();
        let fields = variant
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let ty = &field.ty;
                generics
                    .make_where_clause()
                    .predicates
                    .push(parse_quote!(#ty: ::core::default::Default));
                let member = base::member(field, i);
                quote! { #member: <#ty as ::core::default::Default>::default() }
            })
            .collect::<Vec<_>>();
        let (params, _, bounds) = generics.split_for_impl();
        result.extend(quote! {
            impl #params ::core::default::Default for #name #args #bounds {
                fn default() -> Self {
                    <Self as ::flatty::FlatLayout>::from_init(#init { #(#fields),* }).expect("sized fields fit in their variant")
                }
            }
        });
    }
    for path in &derives.0 {
        let (trait_, method) = match path.segments.last().unwrap().ident.to_string().as_str() {
            "Debug" => (
                quote!(::core::fmt::Debug),
                quote! {
                    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                        ::core::fmt::Debug::fmt(&::flatty::FlatEnum::view(self), f)
                    }
                },
            ),
            "PartialEq" => (
                quote!(::core::cmp::PartialEq),
                quote! {
                    fn eq(&self, other: &Self) -> ::core::primitive::bool {
                        ::core::cmp::PartialEq::eq(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            "Eq" => (quote!(::core::cmp::Eq), quote! {}),
            "Hash" => (
                quote!(::core::hash::Hash),
                quote! {
                    fn hash<__FlattyHasher: ::core::hash::Hasher>(&self, state: &mut __FlattyHasher) {
                        ::core::hash::Hash::hash(&::flatty::FlatEnum::view(self), state)
                    }
                },
            ),
            "PartialOrd" => (
                quote!(::core::cmp::PartialOrd),
                quote! {
                    fn partial_cmp(&self, other: &Self) -> ::core::option::Option<::core::cmp::Ordering> {
                        ::core::cmp::PartialOrd::partial_cmp(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            "Ord" => (
                quote!(::core::cmp::Ord),
                quote! {
                    fn cmp(&self, other: &Self) -> ::core::cmp::Ordering {
                        ::core::cmp::Ord::cmp(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            _ => unreachable!(),
        };
        let mut generics = input.generics.clone();
        for field in data.variants.iter().flat_map(|v| &v.fields) {
            let ty = &field.ty;
            generics.make_where_clause().predicates.push(parse_quote! { #ty: #trait_ });
        }
        let (params, _, bounds) = generics.split_for_impl();
        result.extend(quote! {
            impl #params #trait_ for #name #args #bounds { #method }
        });
    }
    result
}
